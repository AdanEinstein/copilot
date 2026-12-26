// Núcleo de mentira para abrir a UI no navegador (`bun run dev`), sem o app Tauri.
// Só é carregado em desenvolvimento; não entra no build de produção.
import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";

const path = "Reuniões/2026-12-22 1000 Deploy da API de pagamentos.md";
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
};
const cite = (block: number) => `[[${path.replace(".md", "")}#^s${block}]]`;
const status = (state: string, note: string | null = null) => emit("status", { state, message: null, note });
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
let meter = 0;

mockIPC(
  async (cmd) => {
    switch (cmd) {
      case "status":
        return { state: "idle", message: null, note: null };
      case "notes_list":
        return [{ path, date: note.date, start: note.start, title: note.title }];
      case "note_get":
        return note;
      case "config_get":
        return { notes_dir: "~/Documentos/Copilot", model_quality: "claude-opus-5-6", model_live: "claude-haiku-5-5", stt_model: "parakeet", glossary: ["Azure DevOps", "runbook"], audio_retention_days: 7 };
      case "record_start":
        meter = window.setInterval(() => emit("levels", [Math.random() * 0.1, Math.random() * 0.1]), 150);
        return status("recording");
      case "record_pause":
        return;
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
