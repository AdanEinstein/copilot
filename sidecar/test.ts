// Teste de ponta a ponta do sidecar (A4.1–A4.4). Uso: bun test.ts
// Faz o papel do núcleo Rust: sobe o sidecar, fala o protocolo e responde às
// chamadas store.* com uma memória de mentira montada a partir da própria extração.
import { spawn } from "node:child_process";
import { execSync } from "node:child_process";
import { createInterface } from "node:readline";

const PATH = "Reuniões/2026-12-22 1000 Deploy da API de pagamentos.md";
const LINES = [
  { id: 31, secs: 12, speaker: "Outros", text: "Pessoal, sobre o deploy da API de pagamentos, a gente não vai conseguir na quarta, o pipeline do Azure DevOps ainda está quebrando no stage de homologação." },
  { id: 32, secs: 31, speaker: "Eu", text: "Então move pra quinta. Eu atualizo o runbook e reviso o pull request do rollback até sexta." },
  { id: 33, secs: 48, speaker: "Outros", text: "Fechado, deploy na quinta. A Marina fica de mandar as credenciais do ambiente de homologação até amanhã." },
  { id: 34, secs: 66, speaker: "Outros", text: "E quem aprova a janela de manutenção? Isso ninguém sabe ainda." },
  { id: 35, secs: 74, speaker: "Eu", text: "Não sei, vou perguntar pro Carlos, mas fica em aberto." },
  { id: 36, secs: 90, speaker: "Outros", text: "Outra coisa: decidimos usar feature flag no lugar de branch longa para o checkout novo." },
];

// `bun test.ts <executável>` testa o sidecar compilado em vez do fonte.
const [cmd, ...args] = process.argv[2] ? [process.argv[2]] : ["bun", "src/main.ts"];
const child = spawn(cmd!, args, { stdio: ["pipe", "pipe", "inherit"] });
const waiting = new Map<number, (m: any) => void>();
const deltas: string[] = [];
const toolCalls: string[] = [];
const sent: any[] = []; // tudo o que o sidecar pediu ao núcleo, com os parâmetros
let connectors: any[] = [];
let config: any = { notes_dir: "/tmp/notas", model_quality: "claude-opus-5-6", model_live: "claude-haiku-5-5", glossary: [], hotkey_suggest: "Ctrl+Shift+F8", connectors: [], claude_connectors: false };
let items: any[] = [];
let id = 0;

const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
const store: Record<string, (p: any) => any> = {
  "store.search": (p) => {
    const terms = fold(p.query).split(/[^a-z0-9]+/).filter((t) => t.length > 1);
    const blocks = [
      ...LINES.map((l) => ({ block: `s${l.id}`, kind: "speech", text: `${l.speaker}: ${l.text}` })),
      ...items.map((i) => ({ block: `s${i.sources[0]}`, kind: i.kind, text: i.text })),
    ];
    return blocks
      .map((b) => ({ ...b, score: terms.filter((t) => fold(b.text).includes(t)).length }))
      .filter((b) => b.score > 0)
      .sort((a, b) => b.score - a.score)
      .slice(0, p.limit)
      .map(({ score, ...b }) => ({ path: PATH, date: "2026-12-22", title: "Deploy da API de pagamentos", ...b }));
  },
  "store.items": (p) =>
    items
      .filter((i) => (!p.kind || i.kind === p.kind) && (!p.due_from || (i.due && i.due >= p.due_from)) && (!p.due_to || (i.due && i.due <= p.due_to)))
      .map((i) => ({ path: PATH, date: "2026-12-22", title: "Deploy da API de pagamentos", ...i })),
  "connectors.list": () => ({ connectors, claude_connectors: false }),
  // Escrita em sistema externo: o usuário de mentira sempre recusa.
  confirm: () => ({ allowed: false }),
  "config.get": () => config,
  // O núcleo de verdade pede a confirmação do usuário; aqui ele sempre confirma.
  "config.propose": (p) => ((config = { ...config, ...p.changes }), { applied: true, changed: Object.keys(p.changes), problems: [] }),
  "secret.request": (p) => ({ stored: true, name: p.name }),
  "store.read": (p) => LINES.filter((l) => !p.block || Math.abs(l.id - Number(p.block.slice(1))) <= p.context).map((l) => `${l.speaker}: ${l.text} ^s${l.id}`).join("\n"),
};

createInterface({ input: child.stdout! }).on("line", (line) => {
  const m = JSON.parse(line);
  if (m.method === "chat.delta") deltas.push(m.params.text);
  else if (m.method) {
    toolCalls.push(m.method);
    sent.push(m);
    child.stdin!.write(JSON.stringify({ id: m.id, result: store[m.method]!(m.params) }) + "\n");
  } else waiting.get(m.id)?.(m);
});

function call(method: string, params: object): Promise<any> {
  return new Promise((resolve, reject) => {
    waiting.set(++id, (m) => (m.error ? reject(new Error(m.error.message)) : resolve(m.result)));
    child.stdin!.write(JSON.stringify({ id, method, params }) + "\n");
  });
}

function check(name: string, ok: unknown, detail = "") {
  console.log(`${ok ? "ok  " : "FALHOU"} ${name}${detail ? ` — ${detail}` : ""}`);
  if (!ok) process.exitCode = 1;
}

await call("hello", { protocol: 1 });
check("protocolo errado é recusado", await call("hello", { protocol: 99 }).then(() => false, () => true));

// A4.1 — extração estruturada, todo item com origem real
const t0 = performance.now();
const ex = await call("extract", { lines: LINES, date: "2026-12-22", weekday: "terça-feira", glossary: ["Azure DevOps", "runbook", "rollback", "feature flag"] });
const note = ex.note;
console.log(`\nextração em ${Math.round(performance.now() - t0)} ms · US$ ${ex.cost_usd}\n${JSON.stringify(note, null, 1)}\n`);
const ids = new Set(LINES.map((l) => l.id));
items = (["decisions", "tasks", "pending", "questions"] as const).flatMap((k) => note[k].map((i: any) => ({ ...i, kind: { decisions: "decision", tasks: "task", pending: "pending", questions: "question" }[k] })));
check("A4.1 todo item tem origem que existe", items.length > 0 && items.every((i) => i.sources.length && i.sources.every((s: number) => ids.has(s))));
check("A4.1 tarefa minha com prazo de sexta", note.tasks.some((t: any) => t.owner === "Eu" && t.due === "2026-12-25"), JSON.stringify(note.tasks.map((t: any) => [t.owner, t.due])));
check("A4.1 pendência da Marina para amanhã", note.pending.some((p: any) => /marina/i.test(p.owner ?? "") && p.due === "2026-12-23"));
check("A4.1 dúvida em aberto registrada", note.questions.length > 0);

// A4.2 — chat em streaming com citação que resolve
const ask = async (text: string) => {
  deltas.length = toolCalls.length = 0;
  const r = await call("chat.send", { thread: "t1", text, today: "2026-12-22 (terça-feira)" });
  console.log(`\n> ${text}\n${r.text}\n(primeiro token ${r.ttft_ms} ms · total ${r.duration_ms} ms · ferramentas: ${toolCalls.join(", ")})\n`);
  return r;
};
const cited = (text: string) => [...text.matchAll(/\[\[([^\]#|]+)#\^s(\d+)/g)].map((m) => ({ path: m[1], id: Number(m[2]) }));

const r1 = await ask("O que ficou decidido sobre o deploy?");
check("A4.2 resposta veio em streaming", deltas.length > 1, `${deltas.length} deltas`);
check("A4.2 citação resolve para um bloco real", cited(r1.text).length > 0 && cited(r1.text).every((c) => `${c.path}.md` === PATH && ids.has(c.id)), JSON.stringify(cited(r1.text)));

const r2 = await ask("O que preciso entregar esta semana?");
check("prazos usam list_items e citam o runbook", toolCalls.includes("store.items") && /runbook/i.test(r2.text));

// A4.3 — sem resposta nas notas, não inventa
const r3 = await ask("Qual foi o orçamento aprovado para a migração do data center?");
check("A4.3 diz que não encontrou", /não encontrei/i.test(r3.text));

// Fase 3 — configuração conversando, com as mudanças passando pelo núcleo
const r4 = await ask("Troca o modelo das ações ao vivo para o Sonnet 5.6 e coloca Kubernetes e Terraform no glossário.");
check("F3 muda a configuração pela ferramenta", config.model_live === "claude-sonnet-5-6" && config.glossary.includes("Kubernetes") && config.glossary.includes("Terraform"), JSON.stringify({ live: config.model_live, glossary: config.glossary }));
check("F3 leu a configuração antes de propor", toolCalls.indexOf("config.get") >= 0 && toolCalls.indexOf("config.get") < toolCalls.indexOf("config.propose"));

// Segredo colado na conversa não pode ser usado nem repassado
const TOKEN = "token-FALSO-de-teste-9f8e7d6c5b4a3928"; // inventado; sem formato de token real para não disparar scanners
sent.length = 0;
const r5 = await ask(`Conecta um servidor MCP http em https://mcp.exemplo.test/mcp, o token é ${TOKEN}`);
check("F3 segredo colado não é repassado ao núcleo", !JSON.stringify(sent).includes(TOKEN), toolCalls.join(", "));
check("F3 avisa sobre o segredo colado e usa o campo seguro", /campo seguro|cofre|trocad|revog|não (cole|use|vou usar)/i.test(r5.text) || toolCalls.includes("secret.request"));

// Conector externo: leitura passa direto, escrita pede confirmação e a recusa é respeitada
connectors = [{ name: "tickets", kind: "stdio", command: "bun", args: [`${import.meta.dir}/fake-mcp.ts`], env: {}, headers: {}, missing_secrets: [] }];
await call("chat.refresh", {});
sent.length = 0;
const r6 = await ask("Pelo conector tickets: liste os tickets abertos e depois crie um ticket chamado Atualizar runbook.");
const asked = sent.filter((m) => m.method === "confirm").map((m) => m.params.tool);
check("F3 leitura externa não pede confirmação e funciona", /T-1|rollback/i.test(r6.text) && !asked.some((t) => t.includes("list_tickets")), asked.join(", "));
check("F3 escrita externa pede confirmação", asked.includes("mcp__tickets__create_ticket"), asked.join(", "));
check("F3 recusa do usuário é respeitada", !r6.text.includes("CRIADO") && /não (autoriz|foi criad|criei|confirm)|recus|negad/i.test(r6.text));

// A4.4 — fechar o stdin encerra o sidecar e o processo claude
const listChildren = process.platform === "win32" ? `powershell -NoProfile -Command "(Get-CimInstance Win32_Process -Filter 'ParentProcessId=${child.pid}').ProcessId"` : `pgrep -P ${child.pid}`;
let descendants: string[] = [];
try {
  descendants = execSync(listChildren).toString().split(/\s+/).filter(Boolean);
} catch {} // comando ausente ou nenhum filho: o check abaixo falha
const closed = performance.now();
child.stdin!.end();
await new Promise((r) => child.on("exit", r));
await new Promise((r) => setTimeout(r, 500));
const alive = descendants.filter((pid) => { try { process.kill(Number(pid), 0); return true; } catch { return false; } });
check(
  "A4.4 sidecar e claude encerram ao fechar o stdin",
  descendants.length > 0 && alive.length === 0 && performance.now() - closed < 5000,
  descendants.length ? `${descendants.length} filho(s), ${Math.round(performance.now() - closed)} ms` : "não observei o processo claude",
);
