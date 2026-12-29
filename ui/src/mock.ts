// Núcleo de mentira para abrir a UI no navegador (`bun run dev`), sem o app Tauri.
// Só é carregado em desenvolvimento; não entra no build de produção.
import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";

const path = "Reuniões/2026-12-22 1000 Deploy da API de pagamentos.md";
const cite = (block: number) => `[[${path.replace(".md", "")}#^s${block}]]`;
const note = {
  title: "Deploy da API de pagamentos",
  date: "2026-12-22",
  start: "10:00",
  duration_min: 2,
  summary: "O deploy da API de pagamentos foi adiado de quarta para quinta porque o pipeline do Azure DevOps quebra em homologação. Ficou em aberto quem aprova a janela de manutenção.",
  items: [
    { kind: "decision", text: "Deploy passa para quinta.", owner: null, due: null, done: false, sources: [32, 33] },
    { kind: "task", text: "Atualizar o runbook.", owner: "Eu", due: "2026-12-25", done: false, sources: [32] },
    { kind: "pending", text: "Mandar as credenciais de homologação.", owner: "Marina", due: "2026-12-23", done: false, sources: [33] },
    { kind: "question", text: "Quem aprova a janela de manutenção?", owner: null, due: null, done: false, sources: [34] },
  ],
  lines: [
    { id: 31, secs: 12, speaker: "Outros", text: "Sobre o deploy da API de pagamentos, a gente não vai conseguir na quarta, o pipeline do Azure DevOps ainda quebra em homologação." },
    { id: 32, secs: 31, speaker: "Eu", text: "Então move pra quinta. Eu atualizo o runbook até sexta." },
    { id: 33, secs: 48, speaker: "Outros", text: "Fechado, deploy na quinta. A Marina manda as credenciais de homologação até amanhã." },
    { id: 34, secs: 66, speaker: "Outros", text: "E quem aprova a janela de manutenção? Isso ninguém sabe ainda." },
  ],
  actions: [{ secs: 70, kind: "Sugerir resposta", text: `Pergunta: quem aprova a janela de manutenção?\nResposta: Ainda está **em aberto** ${cite(34)}.`, image: null }],
  screens: [{ secs: 40, text: "Azure DevOps aberto no pipeline da API de pagamentos, com a etapa de homologação em vermelho." }],
};
let current = "idle";
let secs = 0; // segundos gravados, sem contar pausas
setInterval(() => current === "recording" && secs++, 1000);
const status = (state: string, note: string | null = null) => {
  current = state;
  if (state !== "recording" && state !== "paused") secs = 0;
  return emit("status", { state, message: null, note, elapsed_secs: secs });
};
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
let meter = 0;
let pending = [{ name: "20261221-150000", started: "2026-12-21 15:00", minutes: 42 }];
// Segunda nota, para exercitar a troca de nota, a busca e a volta do salto da citação.
const older = {
  path: "Reuniões/2026-12-18 1430 Planejamento do trimestre.md",
  title: "Planejamento do trimestre",
  date: "2026-12-18",
  start: "14:30",
  duration_min: 64,
  summary: "O time fechou as três prioridades do trimestre e adiou a migração do banco para depois do deploy da API de pagamentos.",
  items: [{ kind: "task", text: "Escrever a proposta da migração do banco.", owner: "Eu", due: "2027-01-15", done: true, sources: [2] }],
  lines: [
    { id: 1, secs: 20, speaker: "Outros", text: "A prioridade um continua sendo a API de pagamentos." },
    { id: 2, secs: 3725, speaker: "Eu", text: "A migração do banco fica para depois; eu escrevo a proposta em janeiro." },
  ],
};
// Terceira nota, já numa subpasta.
const filed = { ...older, path: "Reuniões/Projeto Pagamentos/Fase 0/2026-12-10 0900 Abertura do projeto.md", title: "Abertura do projeto", date: "2026-12-10", start: "09:00" };
const all = [{ path, ...note }, older, filed]; // da mais nova para a mais antiga
let dirs = ["Projeto Pagamentos", "Projeto Pagamentos/Fase 0", "Pasta vazia"];
let config = { notes_dir: "~/Documentos/Copilot", oldest_first: false, model_quality: "claude-opus-5-6", model_live: "claude-haiku-5-5", stt_model: "parakeet", glossary: ["Azure DevOps", "runbook"], audio_retention_days: 7, live_transcription: true, hotkey_record: "Ctrl+Shift+F7", hotkey_suggest: "Ctrl+Shift+F8", hotkey_explain: "Ctrl+Shift+F9", panel_hidden_from_share: true, screen_context: false, screen_interval_secs: 30, connectors: [], claude_connectors: false, trusted_tools: ["mcp__jira__create_ticket"], onboarded: true };

mockIPC(
  async (cmd, args) => {
    switch (cmd) {
      case "update_check":
        return "9.9.9"; // o aviso de versão nova aparece
      case "update_install":
        await wait(4000);
        throw "Atualização de mentira: no navegador não há o que instalar.";
      case "status":
        return { state: current, message: null, note: null, elapsed_secs: secs };
      case "sessions_pending":
        return pending;
      case "session_reprocess":
        await status("transcribing");
        await wait(1200);
        pending = [];
        return status("idle", path);
      case "session_delete":
        pending = [];
        return;
      case "config_set":
        config = (args as { config: typeof config }).config;
        return [];
      case "chat_interrupt":
        return;
      case "notes_list":
        return (config.oldest_first ? all.toReversed() : all).map((n) => ({ path: n.path, date: n.date, start: n.start, title: n.title }));
      case "notes_context":
        return `Contexto de mentira:\n${(args as { paths: string[] }).paths.join("\n")}`;
      case "folders_list":
        return dirs;
      case "folder_create": {
        const folder = (args as { folder: string }).folder.split("/").map((p) => p.trim()).filter(Boolean).join("/");
        if (dirs.includes(folder)) throw `já existe a pasta "${folder}"`;
        dirs.push(folder);
        return folder;
      }
      case "folder_rename": {
        const { folder, name } = args as { folder: string; name: string };
        const to = [...folder.split("/").slice(0, -1), name.trim()].join("/");
        if (dirs.includes(to) && to !== folder) throw `já existe a pasta "${name}"`;
        const renamed = (p: string) => (`${p}/`.startsWith(`${folder}/`) ? to + p.slice(folder.length) : p);
        dirs = dirs.map(renamed);
        for (const n of all) n.path = `Reuniões/${renamed(n.path.slice(9))}`;
        return to;
      }
      case "folder_delete":
        dirs = dirs.filter((d) => d !== (args as { folder: string }).folder);
        return;
      case "note_move": {
        const { path, folder } = args as { path: string; folder: string };
        if (folder.includes("#")) throw `a pasta "${folder}" não pode ter #`; // um erro, para ver o formulário com ele
        if (folder && !dirs.includes(folder)) dirs.push(folder);
        const found = all.find((n) => n.path === path)!;
        return (found.path = ["Reuniões", ...folder.split("/").filter(Boolean), path.split("/").pop()].join("/"));
      }
      case "note_get":
        return all.find((n) => n.path === (args as { path: string }).path);
      case "item_set_done": {
        const { path, index, done } = args as { path: string; index: number; done: boolean };
        const found = all.find((n) => n.path === path)!;
        found.items[index].done = done;
        return found;
      }
      case "notes_search": {
        const words = (args as { query: string }).query.toLowerCase().split(/\s+/).filter((w) => w.length > 1);
        return all.flatMap((n) => n.lines.filter((l) => words.some((w) => l.text.toLowerCase().includes(w))).map((l) => ({ path: n.path, block: l.id, date: n.date, title: n.title, text: l.text })));
      }
      case "import_pick":
        return "/home/voce/Vídeos/reuniao.mp4";
      case "import_audio":
        await status("transcribing");
        await wait(1200);
        return status("idle", path);
      case "config_get":
        return config;
      case "asks_pending":
        return [];
      case "ask_reply":
        return;
      case "record_start":
        meter = window.setInterval(() => emit("levels", [Math.random() * 0.1, Math.random() * 0.1]), 150);
        return status("recording");
      case "record_pause":
        return status((args as { paused: boolean }).paused ? "paused" : "recording");
      case "record_discard":
        clearInterval(meter);
        return status("idle");
      case "record_stop":
        clearInterval(meter);
        await status("transcribing");
        await wait(1200);
        await status("extracting");
        await wait(1200);
        return status("idle", path);
      case "live_suggest":
      case "live_explain":
      case "live_followup": {
        await emit("live-start", { kind: cmd === "live_explain" ? "Explicar tela" : "Sugerir resposta" });
        const text = `Pergunta: quando sai o deploy da API de pagamentos?\nResposta: Sai na **quinta**; eu fico com o runbook até sexta.\nFontes: ${cite(33)} ${cite(32)}`;
        for (const word of text.split(/(?<= )/)) {
          await wait(30);
          await emit("live-delta", { text: word });
        }
        return emit("live-done", { error: null });
      }
      case "chat_send": {
        const text = `O deploy passou para **quinta** ${cite(33)}. Você ficou de atualizar o runbook até sexta ${cite(32)}.`;
        for (const word of text.split(/(?<= )/)) {
          await wait(40);
          await emit("chat-delta", { text: word });
        }
        return { text, ttft_ms: 900, duration_ms: 2100 };
      }
    }
  },
  { shouldMockEvents: true },
);
