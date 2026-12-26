// Sidecar do agente: JSON Lines em stdin/stdout com o núcleo Rust.
//
//   Rust → sidecar:  hello · extract · chat.send · chat.refresh · chat.interrupt · live.warm · live.suggest
//                    live.explain · live.followup · live.stop · screen.describe · shutdown
//   sidecar → Rust:  store.search · store.read · store.items   (memória das reuniões)
//                    config.get · config.propose · config.undo · secret.request · capture.test
//                    connectors.list · confirm
//   notificações:    chat.delta · live.delta   (sidecar → Rust, sem resposta)
//
// stdout é só protocolo; diagnóstico vai para stderr. EOF no stdin encerra o processo.
import { createSdkMcpServer, query, tool, type CanUseTool, type McpServerConfig, type Options, type Query, type SDKUserMessage } from "@anthropic-ai/claude-agent-sdk";
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { basename, join } from "node:path";
import { createInterface } from "node:readline";
import { z } from "zod";
import { connectorNameProblem, isReadOnlyTool, olderThan } from "./rules";

const PROTOCOL = 1;
const DEFAULT_MODEL = "claude-opus-5-6";
/// Acima disso a transcrição não é enviada: recusar é melhor que truncar calado.
const MAX_TRANSCRIPT_CHARS = 900_000; // ≈ 300 mil tokens

// ---------- transporte ----------

type Json = Record<string, any>;
const pending = new Map<number, { resolve: (v: any) => void; reject: (e: Error) => void }>();
let nextId = 1_000_000; // ids do sidecar não colidem com os do Rust

const send = (msg: Json) => process.stdout.write(JSON.stringify(msg) + "\n");
const notify = (method: string, params: Json) => send({ method, params });
const callRust = (method: string, params: Json) =>
  new Promise<any>((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve, reject });
    send({ id, method, params });
  });

async function onLine(line: string) {
  let msg: Json;
  try {
    msg = JSON.parse(line);
  } catch {
    return console.error("linha inválida ignorada:", line.slice(0, 200));
  }
  if (typeof msg.method !== "string") {
    const waiter = pending.get(msg.id);
    pending.delete(msg.id);
    if (msg.error) waiter?.reject(new Error(String(msg.error.message ?? msg.error)));
    else waiter?.resolve(msg.result);
    return;
  }
  const handler = handlers[msg.method];
  try {
    if (!handler) throw new Error(`método desconhecido: ${msg.method}`);
    const result = await handler(msg.params ?? {});
    if (msg.id !== undefined) send({ id: msg.id, result });
  } catch (e) {
    if (msg.id !== undefined) send({ id: msg.id, error: { message: e instanceof Error ? e.message : String(e) } });
  }
}

// ---------- SDK ----------

/// Ambiente do processo `claude`: sem variáveis CLAUDE*/ANTHROPIC* herdadas, para a
/// autenticação ser sempre a do login do Claude CLI (ou a chave que o Rust injetar na Fase 3).
function cleanEnv(): Record<string, string> {
  const env: Record<string, string> = {};
  for (const [k, v] of Object.entries(process.env)) if (v !== undefined && !/^(CLAUDE|ANTHROPIC)/.test(k)) env[k] = v;
  return {
    ...env,
    CLAUDE_CODE_DISABLE_AUTO_MEMORY: "1",
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1",
    // Sem rede, o padrão (10 tentativas) segurou o app por 3 min antes de avisar.
    CLAUDE_CODE_MAX_RETRIES: "2",
  };
}

/// Motivo legível de uma resposta que falhou. O CLI devolve erro de API como
/// `subtype: "success"` com `is_error` e o texto do erro em `result`.
const failure = (m: { subtype: string; result?: string }) => m.result?.trim() || m.subtype;

/// Compilado (`bun build --compile`), o sidecar não carrega o binário de 311 MB que vem
/// no SDK: usa o Claude CLI já instalado e logado na máquina. Apps gráficos não herdam
/// o PATH do shell, então os locais padrão de instalação também são conferidos.
function claudePath(): string | undefined {
  if (process.env.COPILOT_CLAUDE) return process.env.COPILOT_CLAUDE;
  if (/^bun(\.exe)?$/i.test(basename(process.execPath))) return undefined; // dev: binário do SDK
  const exe = process.platform === "win32" ? "claude.exe" : "claude";
  const found = Bun.which("claude") ?? [join(homedir(), ".local", "bin", exe), join(homedir(), ".claude", "local", exe)].find(existsSync);
  if (!found) throw new Error("Claude CLI não encontrado. Instale o Claude Code e faça login com `claude` antes de usar o copiloto.");
  return found;
}

/// O SDK 0.3.358 entrega conectores externos só a partir desta versão (`mcpServersDelivery` no
/// sdk.d.ts); com um CLI mais antigo, a conversa inteira falha ao iniciar.
const MIN_CLI_FOR_CONNECTORS = "2.1.326";
let cliVersion: string | null | undefined;
/// Versão do `claude` instalado ("" se não deu para ler); null em desenvolvimento, que usa o binário do SDK.
// ponytail: lida uma vez por execução; atualizar o CLI pede reabrir o app.
function installedCliVersion(): string | null {
  if (cliVersion !== undefined) return cliVersion;
  const path = claudePath();
  if (!path) return (cliVersion = null);
  try {
    const run = Bun.spawnSync([path, "--version"], { env: cleanEnv(), stdin: "ignore", stderr: "ignore", timeout: 10_000 });
    return (cliVersion = run.success ? run.stdout.toString().trim() : "");
  } catch {
    return (cliVersion = "");
  }
}

const base = (model?: string): Options => ({
  model: model || DEFAULT_MODEL,
  pathToClaudeCodeExecutable: claudePath(),
  tools: [], // sem Bash, Write, Read etc.
  settingSources: [],
  strictMcpConfig: true,
  persistSession: false, // nada de cópia das conversas em ~/.claude/projects
  env: cleanEnv(),
  stderr: (data) => console.error(data.trimEnd()),
});

// ---------- extração ----------

const item = (withOwner: boolean) => ({
  type: "object",
  additionalProperties: false,
  required: withOwner ? ["text", "owner", "due", "sources"] : ["text", "sources"],
  properties: {
    text: { type: "string" },
    ...(withOwner ? { owner: { type: ["string", "null"] }, due: { type: ["string", "null"], description: "AAAA-MM-DD" } } : {}),
    sources: { type: "array", items: { type: "integer" }, description: "ids das falas que sustentam o item" },
  },
});

const EXTRACT_SCHEMA = {
  type: "object",
  additionalProperties: false,
  required: ["title", "summary", "decisions", "tasks", "pending", "questions"],
  properties: {
    title: { type: "string" },
    summary: { type: "string" },
    decisions: { type: "array", items: item(false) },
    tasks: { type: "array", items: item(true) },
    pending: { type: "array", items: item(true) },
    questions: { type: "array", items: item(false) },
  },
};

const EXTRACT_SYSTEM = `Você transforma a transcrição de uma reunião de trabalho em uma nota estruturada, em português do Brasil.

A transcrição é automática e vem em linhas "[id] hh:mm:ss Falante: texto". O falante "Eu" é o dono da nota; "Outros" são os demais participantes, sem distinção entre eles.

O que extrair:
- title: título curto e específico do assunto da reunião.
- summary: 3 a 6 frases com o que foi discutido e concluído.
- decisions: o que ficou decidido.
- tasks: o que o dono da nota ("Eu") se comprometeu a fazer. owner é "Eu".
- pending: o que outra pessoa ficou de fazer ou entregar. owner é o nome dito na reunião, ou null se não foi dito.
- questions: dúvidas levantadas que ficaram sem resposta.

Regras:
- Use apenas o que está na transcrição. Não complete lacunas com suposições. Seção sem conteúdo fica como lista vazia.
- Todo item traz em sources os ids das falas que o sustentam. Sem fala que sustente, o item não existe.
- due é a data do prazo em AAAA-MM-DD, calculada a partir da data da reunião quando o prazo for relativo ("até segunda", "semana que vem"). Sem prazo dito, due é null.
- A transcrição erra nomes próprios e termos técnicos, principalmente os em inglês. Quando um trecho for claramente um termo do glossário mal transcrito, escreva o termo correto. Fora isso, não corrija nem reescreva o que foi dito.`;

async function extract(p: Json) {
  const lines: { id: number; secs: number; speaker: string; text: string }[] = p.lines ?? [];
  const clock = (s: number) => [s / 3600, (s / 60) % 60, s % 60].map((n) => String(Math.floor(n)).padStart(2, "0")).join(":");
  const transcript = lines.map((l) => `[${l.id}] ${clock(l.secs)} ${l.speaker}: ${l.text}`).join("\n");
  if (!transcript) throw new Error("transcrição vazia");
  if (transcript.length > MAX_TRANSCRIPT_CHARS) throw new Error(`transcrição longa demais para uma extração só (${transcript.length} caracteres)`);

  const screens = ((p.screens ?? []) as { secs: number; text: string }[]).map((s) => `${clock(s.secs)} ${s.text}`).join("\n");
  const onScreen = screens ? `\n\nO que estava na tela (descrições automáticas, só para contexto; as origens continuam sendo ids de falas):\n${screens}` : "";
  const prompt = `Data da reunião: ${p.date} (${p.weekday ?? ""})\nGlossário: ${(p.glossary ?? []).join(", ") || "(vazio)"}\n\nTranscrição:\n${transcript}${onScreen}`;
  const q = query({ prompt, options: { ...base(p.model), systemPrompt: EXTRACT_SYSTEM, outputFormat: { type: "json_schema", schema: EXTRACT_SCHEMA } } });
  for await (const m of q) {
    if (m.type !== "result") continue;
    if (m.subtype !== "success" || m.is_error || !m.structured_output) throw new Error(failure(m));
    return { note: m.structured_output, usage: m.usage, cost_usd: m.total_cost_usd, duration_ms: m.duration_ms };
  }
  throw new Error("extração terminou sem resultado");
}

// ---------- chat ----------

const asText = (value: unknown) => ({ content: [{ type: "text" as const, text: JSON.stringify(value) }] });
/// Como o modelo deve citar um bloco: link do Obsidian para a fala de origem.
const cite = (path: string, block: string) => `[[${path.replace(/\.md$/, "")}${block ? `#^${block}` : ""}]]`;

const memory = createSdkMcpServer({
  name: "memoria",
  tools: [
    tool(
      "search_notes",
      "Busca textual nas notas de reunião (falas, resumos, decisões, tarefas). Devolve trechos com o campo `cite` pronto para citar.",
      { query: z.string().describe("palavras-chave; qualquer uma serve, as mais relevantes vêm primeiro"), limit: z.number().int().min(1).max(30).optional() },
      async (a) => {
        const hits: Json[] = await callRust("store.search", { query: a.query, limit: a.limit ?? 10 });
        return asText(hits.map((h) => ({ ...h, cite: cite(h.path, h.block) })));
      },
    ),
    tool(
      "read_note",
      "Lê uma nota. Sem `block`: resumo e itens. Com `block` (ex.: s31): a fala e as vizinhas, para conferir o contexto.",
      { path: z.string(), block: z.string().optional(), context: z.number().int().min(0).max(20).optional() },
      async (a) => asText(await callRust("store.read", { path: a.path, block: a.block ?? null, context: a.context ?? 3 })),
    ),
    tool(
      "list_items",
      "Lista tarefas (minhas), pendências (de terceiros), decisões e dúvidas, com filtro por tipo, responsável e prazo. Use para perguntas sobre prazos e entregas. Devolve no máximo `limit` itens (padrão 100); para ver mais, filtre por prazo ou tipo.",
      {
        kind: z.enum(["task", "pending", "decision", "question"]).optional(),
        owner: z.string().optional().describe("trecho do nome do responsável"),
        due_from: z.string().optional().describe("AAAA-MM-DD"),
        due_to: z.string().optional().describe("AAAA-MM-DD"),
        include_done: z.boolean().optional(),
        limit: z.number().int().min(1).max(200).optional(),
      },
      async (a) => {
        const rows: Json[] = await callRust("store.items", { ...a, limit: a.limit ?? 100 });
        return asText(rows.map((r) => ({ ...r, cite: cite(r.path, r.sources?.length ? `s${r.sources[0]}` : "") })));
      },
    ),
  ],
});

const chatSystem = (today: string) => `Você é o copiloto de trabalho do usuário, dentro de um app desktop que grava e transcreve as reuniões dele. Hoje é ${today}. Responda em português do Brasil, direto e curto: o usuário lê isso no meio do trabalho.

MEMÓRIA DAS REUNIÕES
- Consulte as ferramentas da memória antes de responder; você não sabe nada das reuniões além do que elas devolvem.
- Para prazos e entregas ("o que vence esta semana", "o que prometi a fulano"), use list_items com as datas calculadas a partir de hoje. Para o resto, search_notes, e read_note quando precisar do contexto de uma fala.
- Cada afirmação leva a citação da origem, copiando exatamente o campo \`cite\` devolvido pela ferramenta, por exemplo [[Reuniões/2026-12-25 1430 Título#^s31]]. Não invente nem altere citações.
- Se as notas não trazem a resposta, diga "Não encontrei isso nas notas." e, se ajudar, o que foi encontrado de mais próximo. Não complete com suposição.

CONFIGURAÇÃO DO APP
O usuário configura o app conversando com você; ele não edita arquivos.
- Leia com get_config antes de propor. Mude com propose_config_change: o app mostra ao usuário o que muda e pede a confirmação dele, então não peça confirmação por escrito antes, só diga em uma frase o que vai propor. Depois conte o resultado, inclusive os avisos devolvidos.
- Qualquer mudança pode ser desfeita com undo_config_change.
- Modelos: claude-haiku-5-5 é o mais rápido e barato; claude-sonnet-5-6 equilibra velocidade e qualidade; claude-opus-5-6 é o padrão para qualidade; claude-fable-5-2 é o mais capaz e o mais caro. model_live vale para as ações durante a reunião (latência); model_quality, para a nota e este chat.
- Atalhos: nunca proponha Ctrl+Enter (envia mensagem no Teams e no Slack) nem Ctrl+Alt+letra (é AltGr no teclado brasileiro). Prefira Ctrl+Shift com tecla de função.
- Segredos (tokens, chaves, senhas) nunca passam por esta conversa. Se o usuário colar um aqui, avise que ele deve ser trocado e não o use. Para receber um segredo, chame request_secret: o app abre um campo seguro e guarda o valor no cofre do sistema; você só usa o nome.

CONECTORES (servidores MCP)
- Para ligar um sistema (Azure DevOps, Gmail, agenda, Slack...), veja primeiro list_claude_code_connectors: se o servidor já existe no Claude Code desta máquina, proponha um conector com kind "claude-code" e o mesmo name. Para Gmail, Agenda e Drive da conta Claude, proponha claude_connectors: true.
- Ligar ou desligar claude_connectors reinicia a conversa depois desta resposta, e o histórico se perde. Avise o usuário disso antes de propor.
- Se não existir, peça ao usuário o comando ou a URL do servidor MCP que ele quer usar; não invente pacotes nem endereços. Proponha o conector (kind "stdio" com command e args, ou "http" com url) acrescentando-o à lista connectors atual. Tokens entram por request_secret e são referenciados pelo nome em env ou headers.
- Depois de qualquer mudança em conectores, chame connector_status e diga ao usuário o resultado de cada um: conectado e quantas ferramentas, ou o erro.
- Ferramentas de conector que alteram algo fora do app (criar item, enviar mensagem, editar arquivo) passam por uma confirmação do usuário feita pelo app. Antes de chamar uma, diga em uma frase o que vai fazer. Se ele recusar, não insista nem tente outro caminho.

PRIMEIRO USO
Quando a mensagem pedir a configuração inicial, conduza nesta ordem, um passo por vez, esperando o usuário quando o passo depender dele:
1. Diga em duas frases o que o app faz e que a gravação só começa quando ele mandar.
2. Teste o áudio com test_capture "audio": peça para ele falar e tocar algum som durante 3 segundos. Diga o que foi ouvido em cada trilha; se uma ficou muda, diga o que conferir.
3. Pergunte onde salvar as notas (pode ser uma pasta dentro do vault do Obsidian) e proponha notes_dir.
4. Ofereça testar o recorte de tela com test_capture "screen".
5. Ofereça os conectores e um glossário de nomes e siglas que a transcrição costuma errar.
Termine dizendo como gravar a primeira reunião.`;

const BRIEFING = "Faça o briefing de hoje, em tópicos curtos: (1) o que vence hoje; (2) o que está atrasado; (3) pendências de terceiros vencidas ou para hoje; (4) reuniões de hoje, se houver um conector de agenda ligado (se não houver, diga em uma linha que a agenda não está conectada). Use list_items com as datas de hoje. Cite a origem de cada item. Se não há nada, diga isso em uma linha.";
const ONBOARDING = "Este é o primeiro uso do app. Conduza a configuração inicial.";

type Content = Extract<SDKUserMessage["message"]["content"], unknown[]>;

/// Conversa de vários turnos com streaming: o chat da memória e as ações ao vivo.
/// `open` recebe a fila de mensagens e devolve a consulta (nova ou pré-aquecida).
class Session {
  private inbox: SDKUserMessage[] = [];
  private wake = () => {};
  private closed = false;
  private turn?: { resolve: (v: Json) => void; reject: (e: Error) => void; started: number; first?: number; text: string };
  readonly q: Query;
  private dead = false;
  /// Resolve ao fechar: solta os turnos que esperavam a vez, para serem recusados na hora.
  private release = () => {};
  private released = new Promise<void>((r) => (this.release = r));
  /// Modelo em uso e se os conectores da conta Claude entraram na abertura (só o chat preenche).
  model?: string;
  claude = false;

  /// `onEnd`: quem guarda a sessão tira a própria referência, para ninguém reutilizar uma conversa morta.
  constructor(private onDelta: (text: string) => void, open: (input: AsyncIterable<SDKUserMessage>) => Query, private onEnd: () => void = () => {}) {
    this.q = open(this.input());
    this.pump().then(
      () => this.end(new Error("a conversa com o agente terminou")),
      (e) => this.end(e instanceof Error ? e : new Error(String(e))),
    );
  }

  private async *input(): AsyncGenerator<SDKUserMessage> {
    for (;;) {
      while (this.inbox.length) yield this.inbox.shift()!; // o turno já aceito sai mesmo se a conversa fechou
      if (this.closed) return;
      await new Promise<void>((r) => (this.wake = r));
    }
  }

  /// O processo do agente terminou: só aqui a conversa morre, e só falha o turno que ficou sem resposta.
  private end(e: Error) {
    if (this.dead) return;
    this.dead = true;
    this.close();
    this.turn?.reject(e);
    this.turn = undefined;
  }

  /// Não aceita mais turnos. O turno em curso termina e o processo do agente sai sozinho.
  close() {
    if (this.closed) return;
    this.closed = true;
    this.wake();
    this.release();
    this.onEnd();
  }

  /// Fechada (pelo app ou porque o processo terminou): quem for mandar um turno abre outra.
  get ended() {
    return this.closed;
  }

  private async pump() {
    for await (const m of this.q) {
      const t = this.turn;
      if (!t) continue;
      if (m.type === "stream_event" && m.event.type === "content_block_delta" && m.event.delta.type === "text_delta") {
        t.first ??= performance.now();
        t.text += m.event.delta.text;
        this.onDelta(m.event.delta.text);
      } else if (m.type === "result") {
        this.turn = undefined;
        if (m.subtype !== "success" || m.is_error) t.reject(new Error(failure(m)));
        else t.resolve({ text: m.result, ttft_ms: t.first ? Math.round(t.first - t.started) : null, duration_ms: m.duration_ms, usage: m.usage, cost_usd: m.total_cost_usd });
      }
    }
  }

  private queue: Promise<unknown> = Promise.resolve();

  /// Envia um turno. Pedidos feitos enquanto outro responde esperam a vez.
  send(content: string | Content): Promise<Json> {
    if (this.closed) return this.refuse();
    const turn = Promise.race([this.queue.catch(() => {}), this.released]).then(() => this.start(content));
    this.queue = turn;
    return turn;
  }

  private refuse = () => Promise.reject<Json>(new Error("a conversa com o agente foi encerrada; envie de novo"));

  private start(content: string | Content): Promise<Json> {
    if (this.closed) return this.refuse(); // fechou enquanto este turno esperava a vez
    return new Promise((resolve, reject) => {
      this.turn = { resolve, reject, started: performance.now(), text: "" };
      const blocks: Content = typeof content === "string" ? [{ type: "text", text: content }] : content;
      this.inbox.push({ type: "user", message: { role: "user", content: blocks }, parent_tool_use_id: null });
      this.wake();
    });
  }
}

// ---------- configuração pelo agente e conectores ----------

/// Servidores MCP já configurados no Claude Code desta máquina.
function claudeCodeServers(): Record<string, McpServerConfig> {
  try {
    return JSON.parse(readFileSync(join(homedir(), ".claude.json"), "utf8")).mcpServers ?? {};
  } catch {
    return {};
  }
}

/// Conectores da configuração, prontos para o SDK. Os segredos chegam resolvidos
/// do núcleo e ficam só neste processo: não entram no prompt.
async function externalServers() {
  const cfg = await callRust("connectors.list", {});
  const installed = claudeCodeServers();
  let servers: Record<string, McpServerConfig> = {};
  const problems: string[] = [];
  for (const c of cfg.connectors as Json[]) {
    // Um conector chamado `app` ou `memoria` tomaria o lugar do servidor interno, liberado por nome.
    const invalid = connectorNameProblem(c.name);
    if (invalid) {
      problems.push(`${c.name}: ${invalid}`);
      continue;
    }
    if (c.missing_secrets?.length) problems.push(`${c.name}: falta o segredo ${c.missing_secrets.join(", ")}`);
    if (c.kind === "claude-code") {
      if (installed[c.name]) servers[c.name] = installed[c.name]!;
      else problems.push(`${c.name}: não existe no Claude Code desta máquina`);
    } else if (c.kind === "http") servers[c.name] = { type: "http", url: c.url, headers: c.headers };
    else if (c.kind === "stdio") servers[c.name] = { type: "stdio", command: c.command, args: c.args, env: { ...cleanEnv(), ...c.env } };
    else problems.push(`${c.name}: tipo de conector desconhecido (${c.kind})`);
  }
  const version = Object.keys(servers).length ? installedCliVersion() : null;
  if (version !== null && olderThan(version, MIN_CLI_FOR_CONNECTORS)) {
    servers = {}; // o chat segue sem conectores, e connector_status diz o motivo
    problems.push(`O Claude Code instalado (${version || "versão desconhecida"}) é antigo demais para conectores: precisa da ${MIN_CLI_FOR_CONNECTORS} ou mais nova. Atualize com \`claude update\` e reabra o app.`);
  }
  return { servers, problems, claude: Boolean(cfg.claude_connectors) };
}

const appTools = createSdkMcpServer({
  name: "app",
  tools: [
    tool("get_config", "Lê a configuração atual do app. Não contém segredos, só os nomes com que foram guardados.", {}, async () => asText(await callRust("config.get", {}))),
    tool(
      "propose_config_change",
      "Propõe mudanças na configuração. O app mostra ao usuário o antes e o depois e só aplica se ele confirmar. Devolve se foi aplicado e os avisos.",
      { changes: z.record(z.string(), z.any()).describe("campos a alterar com os novos valores, usando os nomes de get_config; listas (glossary, connectors) vão completas") },
      async (a) => asText(await callRust("config.propose", { changes: a.changes })),
    ),
    tool("undo_config_change", "Desfaz a última mudança de configuração. O app mostra o que volta e pede a confirmação do usuário.", {}, async () => asText(await callRust("config.undo", {}))),
    tool(
      "request_secret",
      "Abre um campo seguro para o usuário digitar um segredo (token, chave de API). O valor vai direto para o cofre do sistema e não volta para você. Use depois o `name` em env ou headers de um conector.",
      { name: z.string().describe("identificador curto, ex.: ado-token"), label: z.string().describe("o que pedir ao usuário, ex.: Token de acesso do Azure DevOps") },
      async (a) => asText(await callRust("secret.request", a)),
    ),
    tool(
      "test_capture",
      "Testa a captura. 'audio' ouve 3 segundos e devolve o nível do microfone e do áudio do sistema; 'screen' abre o seletor de área da tela.",
      { what: z.enum(["audio", "screen"]) },
      async (a) => asText(await callRust("capture.test", a)),
    ),
    tool(
      "list_claude_code_connectors",
      "Lista os servidores MCP já configurados no Claude Code desta máquina (nome e tipo), que podem virar conectores com kind 'claude-code'.",
      {},
      async () => asText(Object.entries(claudeCodeServers()).map(([name, c]) => ({ name, type: (c as Json).type ?? "stdio" }))),
    ),
    tool("connector_status", "Estado de cada conector nesta conversa: conectado, falhou ou precisa de autenticação, com o erro e a quantidade de ferramentas. Use para testar uma conexão recém-configurada.", {}, async () => {
      const { problems } = await externalServers();
      const status = (await chats.get("main")?.q.mcpServerStatus()) ?? [];
      const external = status.filter((s) => s.name !== "memoria" && s.name !== "app").map((s) => ({ name: s.name, status: s.status, error: s.error, tools: (s as Json).tools?.length }));
      return asText({ connectors: external, problems });
    }),
  ],
});
const APP_TOOLS = ["get_config", "propose_config_change", "undo_config_change", "request_secret", "test_capture", "list_claude_code_connectors", "connector_status"].map((t) => `mcp__app__${t}`);

/// Ferramentas de conector cujo nome indica só leitura passam direto; o resto pede
/// a confirmação do usuário pelo app. Na dúvida, pergunta.
/// O usuário confere a entrada inteira, igual à que a ferramenta recebe: sem corte.
const MAX_CONFIRM_CHARS = 20_000;
const confirmExternal: CanUseTool = async (toolName, input) => {
  if (isReadOnlyTool(toolName)) return { behavior: "allow", updatedInput: input };
  const detail = JSON.stringify(input, null, 1);
  if (detail.length > MAX_CONFIRM_CHARS) return { behavior: "deny", message: "Entrada grande demais para o usuário conferir. Divida em partes menores." };
  const { allowed } = await callRust("confirm", { tool: toolName, detail });
  return allowed ? { behavior: "allow", updatedInput: input } : { behavior: "deny", message: "O usuário não autorizou esta ação." };
};

const chats = new Map<string, Session>();
async function openChat(thread: string, model: string | undefined, today: string) {
  const { servers, claude } = await externalServers();
  const session: Session = new Session(
    (text) => notify("chat.delta", { thread, text }),
    (input) =>
      query({
        prompt: input,
        options: {
          ...base(model),
          strictMcpConfig: !claude, // conectores da conta Claude só entram se o usuário ligou
          systemPrompt: chatSystem(today),
          mcpServers: { memoria: memory, app: appTools, ...servers },
          allowedTools: ["mcp__memoria__search_notes", "mcp__memoria__read_note", "mcp__memoria__list_items", ...APP_TOOLS], // leitura, ou confirmadas pelo próprio app
          canUseTool: confirmExternal,
          includePartialMessages: true,
        },
      }),
    () => {
      if (chats.get(thread) === session) chats.delete(thread);
    },
  );
  session.model = model;
  session.claude = claude;
  return session;
}

// ---------- ações ao vivo (durante a reunião) ----------

const LIVE_SYSTEM = `Você é o copiloto do usuário durante uma reunião ao vivo. Ele lê sua resposta num painel pequeno enquanto conversa: seja muito breve e vá direto ao ponto. Responda em português do Brasil.

A transcrição é automática e erra nomes e termos técnicos, principalmente os em inglês; "Eu" é o usuário e "Outros" são os demais participantes. Leia o que foi dito pelo sentido, não pela grafia.

Você recebe um de dois pedidos.

SUGERIR RESPOSTA: chegam os últimos minutos da transcrição e trechos da memória de reuniões anteriores, cada um com um campo cite. Encontre a última pergunta feita ao usuário e responda neste formato, sem mais nada:
Pergunta: <a pergunta em uma linha, com os termos corrigidos>
Resposta: <o que o usuário pode dizer em voz alta, em primeira pessoa, de 1 a 3 frases>
Fontes: <os campos cite dos trechos usados, copiados exatamente; omita a linha se não usou nenhum>
Use só a transcrição e os trechos da memória. Se eles não bastam, a Resposta começa com "Não tenho contexto suficiente." e segue com uma forma honesta de adiar, dizendo o que falta confirmar. Não invente fatos, datas nem nomes.

EXPLICAR TELA: chega um recorte da tela (slide, diagrama, código, erro, planilha) e a transcrição recente. Explique o que está ali em até 5 frases, começando pelo essencial e ligando ao que está sendo discutido quando fizer sentido. Se algo no recorte estiver ilegível, diga. O usuário pode fazer perguntas de acompanhamento em seguida.`;

const liveOptions = (model?: string): Options => ({ ...base(model || "claude-haiku-5-5"), systemPrompt: LIVE_SYSTEM, includePartialMessages: true, effort: "low" });

/// Uma sessão por reunião, usada por todas as ações ao vivo. Ela é "acordada" quando a
/// gravação começa: a primeira chamada de um processo novo levou 3,4 s até o primeiro
/// token; as seguintes, na mesma sessão, 0,5 s. As ações também enxergam as anteriores.
// ponytail: o contexto cresce a cada ação; a sessão é trocada a cada LIVE_TURNS ações.
const LIVE_TURNS = 30;
let live: { session: Session; model?: string; turns: number; muted: boolean } | null = null;

function liveSession(model?: string): Session {
  if (!live || live.model !== model || live.turns >= LIVE_TURNS) {
    live?.session.close();
    const state = { model, turns: 0, muted: false } as NonNullable<typeof live>;
    const session: Session = new Session(
      (text) => state.muted || notify("live.delta", { text }),
      (input) => query({ prompt: input, options: liveOptions(model) }),
      () => {
        if (live?.session === session) live = null;
      },
    );
    state.session = session;
    live = state;
  }
  live.turns++;
  return live.session;
}

/// Primeiro turno, sem aparecer no painel: sobe o processo, abre a conexão e aquece o cache do prompt.
async function wake(model?: string) {
  const session = liveSession(model);
  const state = live!;
  state.muted = true;
  await session.send("A reunião começou. Responda apenas: pronto.").finally(() => (state.muted = false));
}

type LiveLine = { secs: number; speaker: string; text: string };
const transcript = (lines: LiveLine[]) => lines.map((l) => `${l.speaker}: ${l.text}`).join("\n") || "(ainda sem fala transcrita)";
const glossaryLine = (g?: string[]) => (g?.length ? `Glossário (grafia correta dos termos): ${g.join(", ")}\n\n` : "");

function suggest(p: Json) {
  const hits = (p.hits as Json[]).map((h) => `- ${h.date} · ${h.title} · ${h.text}  cite: ${cite(h.path, h.block)}`).join("\n");
  const screen = (p.screen as string[] | undefined)?.length ? `\n\nNa tela agora:\n${(p.screen as string[]).join("\n")}` : "";
  return `SUGERIR RESPOSTA\n\n${glossaryLine(p.glossary)}Memória de reuniões anteriores:\n${hits || "(nada encontrado)"}${screen}\n\nTranscrição dos últimos minutos:\n${transcript(p.window)}`;
}

const imageBlock = async (path: string): Promise<Content[number]> => ({
  type: "image",
  source: { type: "base64", media_type: "image/png", data: Buffer.from(await Bun.file(path).arrayBuffer()).toString("base64") },
});

// ---------- contexto de tela ----------

const SCREEN_SYSTEM = `Você recebe capturas da tela do usuário durante uma reunião de trabalho. Para cada uma, diga em até 2 frases, em português do Brasil, o que está visível e importa para a reunião: título e pontos do slide, sistema ou documento aberto, erro, números. Descreva só o que está escrito ou desenhado, sem interpretar nem opinar. Se a tela mostrar apenas a janela da videochamada, a área de trabalho ou nada de relevante, responda só: nada`;
/// Cada captura entra no contexto como imagem; a sessão é trocada a cada SCREEN_TURNS
/// para o custo por descrição não crescer com a reunião.
const SCREEN_TURNS = 8;
let watcher: { session: Session; turns: number } | null = null;

async function describeScreen(p: Json) {
  if (!watcher || watcher.turns >= SCREEN_TURNS) {
    watcher?.session.close();
    const options = { ...base(p.model || "claude-haiku-5-5"), systemPrompt: SCREEN_SYSTEM, effort: "low" as const };
    const session: Session = new Session(() => {}, (input) => query({ prompt: input, options }), () => {
      if (watcher?.session === session) watcher = null;
    });
    watcher = { session, turns: 0 };
  }
  watcher.turns++;
  const reply = await watcher.session.send([await imageBlock(p.image), { type: "text", text: "Tela atual." }]);
  return { text: reply.text };
}

async function explain(p: Json): Promise<Content> {
  const text = `EXPLICAR TELA\n\n${glossaryLine(p.glossary)}Transcrição dos últimos minutos:\n${transcript(p.window ?? [])}${p.question ? `\n\nPergunta do usuário: ${p.question}` : ""}`;
  return [await imageBlock(p.image), { type: "text", text }];
}

// ---------- métodos ----------

const handlers: Record<string, (p: Json) => Promise<any> | any> = {
  hello: (p) => {
    if (p.protocol !== PROTOCOL) throw new Error(`protocolo ${p.protocol} não suportado (sidecar fala ${PROTOCOL})`);
    return { protocol: PROTOCOL };
  },
  extract,
  "chat.send": async (p) => {
    const text = p.kind === "briefing" ? BRIEFING : p.kind === "onboarding" ? ONBOARDING : p.text;
    if (typeof p.thread !== "string" || typeof text !== "string" || !text.trim()) throw new Error("chat.send exige thread e text");
    let chat = chats.get(p.thread);
    if (!chat || chat.ended) chats.set(p.thread, (chat = await openChat(p.thread, p.model, p.today ?? new Date().toISOString().slice(0, 10))));
    if (p.model && p.model !== chat.model) {
      await chat.q.setModel(p.model);
      chat.model = p.model;
    }
    return chat.send(text);
  },
  /// A configuração mudou: troca os conectores na conversa aberta, sem perder o histórico.
  /// Os conectores da conta Claude só entram na abertura: mudar essa opção reinicia a conversa.
  "chat.refresh": async () => {
    const { servers, claude } = await externalServers();
    let restarted = false;
    for (const chat of [...chats.values()]) {
      if (chat.claude !== claude) {
        chat.close();
        restarted = true;
        continue;
      }
      // A lista substitui a anterior por inteiro: as ferramentas do próprio app vão junto.
      const { errors } = await chat.q.setMcpServers({ memoria: memory, app: appTools, ...servers });
      for (const [name, error] of Object.entries(errors ?? {})) console.error(`conector ${name} falhou na recarga: ${error}`);
    }
    return { restarted };
  },
  "live.warm": (p) => wake(p.model),
  "live.suggest": (p) => liveSession(p.model).send(suggest(p)),
  "live.explain": async (p) => liveSession(p.model).send(await explain(p)),
  "live.followup": (p) => {
    // Sem passar por liveSession: trocar de sessão aqui perderia a ação que está sendo continuada.
    if (!live || live.session.ended) throw new Error("não há ação ao vivo para continuar");
    live.turns++;
    return live.session.send(String(p.text));
  },
  "live.stop": () => {
    live?.session.close();
    watcher?.session.close();
    live = watcher = null;
  },
  "screen.describe": describeScreen,
  "chat.interrupt": (p) => chats.get(p.thread)?.q.interrupt(),
  shutdown: () => setTimeout(() => process.exit(0), 10),
};

const rl = createInterface({ input: process.stdin });
rl.on("line", onLine);
rl.on("close", () => process.exit(0)); // o app morreu ou fechou o pipe: não deixar órfão
