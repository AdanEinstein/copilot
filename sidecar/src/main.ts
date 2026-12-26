// Sidecar do agente: JSON Lines em stdin/stdout com o núcleo Rust.
//
//   Rust → sidecar:  hello · extract · chat.send · chat.interrupt · shutdown
//   sidecar → Rust:  store.search · store.read · store.items   (ferramentas do agente)
//   notificações:    chat.delta
//
// stdout é só protocolo; diagnóstico vai para stderr. EOF no stdin encerra o processo.
import { createSdkMcpServer, query, tool, type Options, type Query, type SDKUserMessage } from "@anthropic-ai/claude-agent-sdk";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { basename, join } from "node:path";
import { createInterface } from "node:readline";
import { z } from "zod";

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
  return { ...env, CLAUDE_CODE_DISABLE_AUTO_MEMORY: "1", CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1" };
}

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

  const prompt = `Data da reunião: ${p.date} (${p.weekday ?? ""})\nGlossário: ${(p.glossary ?? []).join(", ") || "(vazio)"}\n\nTranscrição:\n${transcript}`;
  const q = query({ prompt, options: { ...base(p.model), systemPrompt: EXTRACT_SYSTEM, outputFormat: { type: "json_schema", schema: EXTRACT_SCHEMA } } });
  for await (const m of q) {
    if (m.type !== "result") continue;
    if (m.subtype !== "success" || !m.structured_output) throw new Error(`extração falhou: ${m.subtype}`);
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
      "Lista tarefas (minhas), pendências (de terceiros), decisões e dúvidas, com filtro por tipo, responsável e prazo. Use para perguntas sobre prazos e entregas.",
      {
        kind: z.enum(["task", "pending", "decision", "question"]).optional(),
        owner: z.string().optional().describe("trecho do nome do responsável"),
        due_from: z.string().optional().describe("AAAA-MM-DD"),
        due_to: z.string().optional().describe("AAAA-MM-DD"),
        include_done: z.boolean().optional(),
      },
      async (a) => {
        const rows: Json[] = await callRust("store.items", a);
        return asText(rows.map((r) => ({ ...r, cite: cite(r.path, r.sources?.length ? `s${r.sources[0]}` : "") })));
      },
    ),
  ],
});

const chatSystem = (today: string) => `Você é o copiloto de trabalho do usuário. Responde perguntas sobre as reuniões dele consultando as notas pelas ferramentas da memória. Hoje é ${today}.

- Consulte as ferramentas antes de responder; você não sabe nada das reuniões além do que elas devolvem.
- Para prazos e entregas ("o que vence esta semana", "o que prometi a fulano"), use list_items com as datas calculadas a partir de hoje. Para o resto, search_notes, e read_note quando precisar do contexto de uma fala.
- Cada afirmação leva a citação da origem, copiando exatamente o campo \`cite\` devolvido pela ferramenta, por exemplo [[Reuniões/2026-12-25 1430 Título#^s31]]. Não invente nem altere citações.
- Se as notas não trazem a resposta, diga "Não encontrei isso nas notas." e, se ajudar, o que foi encontrado de mais próximo. Não complete com suposição.
- Responda em português do Brasil, direto e curto: o usuário lê isso no meio do trabalho.`;

class Chat {
  private inbox: SDKUserMessage[] = [];
  private wake = () => {};
  private turn?: { resolve: (v: Json) => void; reject: (e: Error) => void; started: number; first?: number; text: string };
  readonly q: Query;

  constructor(readonly thread: string, model: string | undefined, today: string) {
    this.q = query({
      prompt: this.input(),
      options: {
        ...base(model),
        systemPrompt: chatSystem(today),
        mcpServers: { memoria: memory },
        allowedTools: ["mcp__memoria__search_notes", "mcp__memoria__read_note", "mcp__memoria__list_items"], // só leitura
        includePartialMessages: true,
      },
    });
    this.pump().catch((e) => this.turn?.reject(e instanceof Error ? e : new Error(String(e))));
  }

  private async *input(): AsyncGenerator<SDKUserMessage> {
    for (;;) {
      while (this.inbox.length) yield this.inbox.shift()!;
      await new Promise<void>((r) => (this.wake = r));
    }
  }

  private async pump() {
    for await (const m of this.q) {
      const t = this.turn;
      if (!t) continue;
      if (m.type === "stream_event" && m.event.type === "content_block_delta" && m.event.delta.type === "text_delta") {
        t.first ??= performance.now();
        t.text += m.event.delta.text;
        notify("chat.delta", { thread: this.thread, text: m.event.delta.text });
      } else if (m.type === "result") {
        this.turn = undefined;
        if (m.subtype !== "success") t.reject(new Error(`chat falhou: ${m.subtype}`));
        else t.resolve({ text: m.result, ttft_ms: t.first ? Math.round(t.first - t.started) : null, duration_ms: m.duration_ms, usage: m.usage, cost_usd: m.total_cost_usd });
      }
    }
  }

  send(text: string): Promise<Json> {
    if (this.turn) return Promise.reject(new Error("já existe uma resposta em andamento nesta conversa"));
    return new Promise((resolve, reject) => {
      this.turn = { resolve, reject, started: performance.now(), text: "" };
      this.inbox.push({ type: "user", message: { role: "user", content: [{ type: "text", text }] }, parent_tool_use_id: null });
      this.wake();
    });
  }
}

const chats = new Map<string, Chat>();

// ---------- métodos ----------

const handlers: Record<string, (p: Json) => Promise<any> | any> = {
  hello: (p) => {
    if (p.protocol !== PROTOCOL) throw new Error(`protocolo ${p.protocol} não suportado (sidecar fala ${PROTOCOL})`);
    return { protocol: PROTOCOL };
  },
  extract,
  "chat.send": (p) => {
    if (typeof p.thread !== "string" || typeof p.text !== "string" || !p.text.trim()) throw new Error("chat.send exige thread e text");
    let chat = chats.get(p.thread);
    if (!chat) chats.set(p.thread, (chat = new Chat(p.thread, p.model, p.today ?? new Date().toISOString().slice(0, 10))));
    return chat.send(p.text);
  },
  "chat.interrupt": (p) => chats.get(p.thread)?.q.interrupt(),
  shutdown: () => setTimeout(() => process.exit(0), 10),
};

const rl = createInterface({ input: process.stdin });
rl.on("line", onLine);
rl.on("close", () => process.exit(0)); // o app morreu ou fechou o pipe: não deixar órfão
