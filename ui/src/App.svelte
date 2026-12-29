<!-- Janela principal: gravação, notas, busca e chat. -->
<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount, tick } from "svelte";
  import Busy from "./Busy.svelte";
  import Splash from "./Splash.svelte";
  import { parts } from "./text";

  type Status = { state: string; message: string | null; note: string | null; elapsed_secs?: number };
  type Item = { kind: string; text: string; owner: string | null; due: string | null; done: boolean; sources: number[] };
  type Line = { id: number; secs: number; speaker: string; text: string };
  type Action = { secs: number; kind: string; text: string; image: string | null };
  type Screen = { secs: number; text: string };
  type Note = { title: string; date: string; start: string; duration_min: number; summary: string; items: Item[]; lines: Line[]; actions?: Action[]; screens?: Screen[] };
  type Meta = { path: string; date: string; start: string; title: string };
  type Hit = { path: string; block: number | null; date: string; title: string; text: string }; // block: fala de origem, quando o trecho é uma fala
  type Pending = { name: string; started: string; minutes: number }; // started: AAAA-MM-DD HH:MM
  type Config = { notes_dir: string; oldest_first: boolean; model_quality: string; model_live: string; stt_model: string; glossary: string[]; audio_retention_days: number; live_transcription: boolean; hotkey_record: string; hotkey_suggest: string; hotkey_explain: string; panel_hidden_from_share: boolean; screen_context: boolean; screen_interval_secs: number; connectors: unknown[]; claude_connectors: boolean; trusted_tools: string[]; onboarded: boolean };
  /// Pergunta do agente que só o usuário responde: confirmação ou campo seguro.
  type Ask = { id: number; kind: "confirm" | "secret"; title: string; lines: string[]; allow_always?: boolean };
  type Message = { role: "user" | "assistant"; text: string; meta?: string };

  const SECTIONS = [
    ["decision", "Decisões"],
    ["task", "Tarefas"],
    ["pending", "Pendências de terceiros"],
    ["question", "Dúvidas em aberto"],
  ] as const;
  const CHECKABLE = ["task", "pending"]; // os tipos que a nota grava com caixa
  const LABEL: Record<string, string> = {
    idle: "Pronto",
    recording: "Gravando",
    paused: "Em pausa",
    transcribing: "Gerando a nota: transcrevendo…",
    extracting: "Gerando a nota: resumo e tarefas…",
    discarding: "Descartando…",
    error: "Erro",
  };
  const LEVELS = [
    ["Eu", "Nível do microfone (Eu)"],
    ["Outros", "Nível do áudio do sistema (Outros)"],
  ];
  // Os nomes que o núcleo aceita, com o que muda para quem escolhe.
  const STT = [
    ["parakeet", "Parakeet: rápido, detecta o idioma sozinho"],
    ["whisper-small", "Whisper small: sempre em português, mais leve"],
    ["whisper-turbo", "Whisper turbo: sempre em português, mais preciso e mais lento"],
  ];
  const MODEL_FIELDS = [
    ["Modelo das notas e do chat", "model_quality"],
    ["Modelo das ações ao vivo", "model_live"],
  ] as const;
  const MODELS = ["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5"]; // sugestões: o campo aceita outro nome
  const EXAMPLES = ["O que preciso entregar esta semana?", "O que ficou decidido sobre o deploy?"];
  const ARM_MS = 10000; // quanto uma confirmação fica armada

  let status = $state<Status>({ state: "idle", message: null, note: null });
  const BARS = 28; // medidas de 150 ms à vista: uns 4 s de fala
  const still = () => [Array<number>(BARS).fill(0), Array<number>(BARS).fill(0)];
  let wave = $state(still()); // nível recente de cada trilha, o mais novo por último
  const strips: HTMLElement[] = [];
  let elapsed = $state(0);
  let notes = $state<Meta[]>([]);
  let expanded = $state<string[]>(JSON.parse(localStorage.getItem("pastas") ?? "[]")); // pastas abertas na lista: sobrevivem à janela fechada
  let picked = $state<string[] | null>(null); // reuniões marcadas para copiar; null: fora do modo de seleção
  let dragging = $state<string | null>(null); // reunião sendo arrastada na lista
  let over = $state<string | null>(null); // pasta sob o arrasto; "" é fora das pastas
  let onDisk = $state<string[]>([]); // pastas de `Reuniões/`, inclusive as vazias
  let naming = $state<{ parent: string; old: string; name: string } | null>(null); // nome de pasta sendo digitado na lista; `old` vazia: pasta nova
  let moving = $state(false); // o formulário de pasta da nota aberta
  let folder = $state(""); // pasta digitada nele
  let unreadable = $state(false); // a pasta das notas não abriu: diferente de vazia
  let current = $state<{ path: string; note: Note } | null>(null);
  let highlight = $state<number | null>(null);
  let origin = $state<{ path: string; title: string; top: number } | null>(null); // de onde o salto da citação saiu
  let article = $state<HTMLElement>();
  let query = $state("");
  let hits = $state<Hit[] | null>(null); // null: sem busca em curso
  let chat = $state<Message[]>([]);
  let messages = $state<HTMLElement>();
  let chatOpen = $state<boolean | null>(null); // null: o Copiloto segue a largura da janela
  let innerWidth = $state(1180);
  let widths = $state<{ nav?: number; chat?: number }>(JSON.parse(localStorage.getItem("larguras") ?? "{}")); // colunas ajustadas à mão; sem valor, a largura acompanha a janela
  let draft = $state("");
  let busy = $state(false);
  let config = $state<Config | null>(null);
  let glossary = $state("");
  let hotkey = $state(""); // atalho de gravar, para mostrar nos botões
  let error = $state("");
  let notice = $state(""); // aviso que não é erro; some no próximo comando ou status
  let update = $state(""); // versão mais nova publicada; vazio quando não há
  let updating = $state(false); // baixando e instalando a versão nova
  let asks = $state<Ask[]>([]);
  let secret = $state("");
  let reveal = $state(false); // mostra o segredo digitado
  let importing = $state("");
  let pending = $state<Pending[]>([]);
  let armed = $state(""); // confirmação armada: "discard", "replace" ou "delete:<gravação>"
  let starting = $state(false);
  let sending = $state(false); // importação em andamento
  let reextracting = $state(""); // caminho da nota sendo gerada de novo
  let back = ""; // controle que recebe o foco quando a barra troca de estado

  const recording = $derived(status.state === "recording" || status.state === "paused");
  const working = $derived(["transcribing", "extracting", "discarding"].includes(status.state));
  const movable = $derived(!working && !reextracting); // mudar de lugar a nota que está sendo gerada deixaria duas
  const chatVisible = $derived(chatOpen ?? innerWidth >= 1000);
  const fit = (min: number, v: number, max: number) => Math.round(Math.max(min, Math.min(v, max)));
  // Larguras das colunas em px: a escolhida ou a proporcional, sem deixar a nota com menos de 320. A lista tem a preferência.
  const navMax = $derived(innerWidth - 320 - (chatVisible ? 300 : 0));
  const navWidth = $derived(fit(180, widths.nav ?? fit(180, innerWidth * 0.22, 230), navMax));
  const chatMax = $derived(innerWidth - 320 - navWidth);
  const chatWidth = $derived(fit(300, widths.chat ?? fit(300, innerWidth * 0.31, 360), chatMax));
  const clock = (s: number) => [s / 3600, (s / 60) % 60, s % 60].map((n) => String(Math.floor(n)).padStart(2, "0")).join(":");
  /// Horário de uma fala: mm:ss em reunião de menos de uma hora.
  const stamp = (s: number, long: boolean) => (long ? clock(s) : clock(s).slice(3));
  const day = (iso: string) => iso.split("-").reverse().join("/");
  const source = (path: string) => path.replace(/^.*\//, "").replace(/\.md$/, "");
  /// Pasta da nota, sem o `Reuniões/` de fora; vazia se ela não está em nenhuma.
  const folderOf = (path: string) => path.replace(/^Reuniões\//, "").split("/").slice(0, -1).join("/");
  /// A pasta e as que a contêm: "A/B" → ["A", "A/B"].
  const lineage = (f: string) => f.split("/").filter(Boolean).map((_, i, all) => all.slice(0, i + 1).join("/"));
  // As do disco e as das notas: a pasta das notas pode ter reuniões fora de `Reuniões/`.
  const folders = $derived([...new Set([...onDisk, ...notes.flatMap((n) => lineage(folderOf(n.path)))])].sort((a, b) => a.localeCompare(b, "pt-BR", { numeric: true })));
  /// Reuniões da pasta e das subpastas dela.
  const inside = (f: string) => notes.filter((n) => lineage(folderOf(n.path)).includes(f));
  // Sai da lista atual: o que mudou de lugar ou foi apagado depois de marcado não vai junto.
  const chosen = $derived(notes.filter((n) => picked?.includes(n.path)));
  const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
  const focus = (el: HTMLElement) => el.focus();

  /// Roda um comando do núcleo e mostra o erro em vez de engolir.
  async function run<T>(cmd: string, args?: Record<string, unknown>): Promise<T | undefined> {
    try {
      error = notice = "";
      return await invoke<T>(cmd, args);
    } catch (e) {
      error = String(e);
    }
  }

  /// O núcleo baixa, confere a assinatura, instala e reabre o app; se der certo, esta janela nem vê a resposta.
  async function installUpdate() {
    updating = true;
    await run("update_install");
    updating = false;
  }

  /// O núcleo sabe quanto já foi gravado; o contador da janela só preenche entre um status e outro.
  function applyStatus(s: Status) {
    status = s;
    notice = "";
    if (typeof s.elapsed_secs === "number") elapsed = s.elapsed_secs;
  }

  /// Roda sozinha a cada status: fora do `run`, para não apagar um erro que o usuário ainda não leu.
  async function refresh() {
    const [list, dirs] = await Promise.all([invoke<Meta[]>("notes_list").catch(() => undefined), invoke<string[]>("folders_list").catch(() => [])]);
    unreadable = !list;
    notes = list ?? [];
    onDisk = dirs;
  }

  function expand(list: string[]) {
    expanded = list;
    localStorage.setItem("pastas", JSON.stringify(list));
  }

  function toggle(f: string, on: boolean) {
    if (on !== expanded.includes(f)) expand(on ? [...expanded, f] : expanded.filter((x) => x !== f));
  }

  /// Ajusta a largura da lista ou do Copiloto; sem `width`, volta à proporcional.
  function resize(side: "nav" | "chat", width?: number) {
    widths[side] = width === undefined ? undefined : side === "nav" ? fit(180, width, navMax) : fit(300, width, chatMax);
    localStorage.setItem("larguras", JSON.stringify(widths));
  }

  /// Abre o campo de nome na própria lista: pasta nova dentro de `parent` ou, com `old`, o nome novo dela.
  function nameFolder(parent: string, old = "") {
    naming = { parent, old, name: old.split("/").pop()! };
    if (parent) toggle(parent, true);
  }

  /// Fecha o campo de nome e leva o foco para a pasta `f`; sem pasta, para o botão "Nova pasta".
  async function named(f = naming?.old || naming?.parent) {
    naming = null;
    await tick();
    document.querySelector<HTMLElement>(f ? `[data-folder="${CSS.escape(f)}"]` : '[data-trigger="folder"]')?.focus();
  }

  /// Cria ou renomeia. Se o núcleo recusar, o campo fica aberto, com o erro à vista.
  async function saveFolder() {
    if (!naming) return;
    const { parent, old, name } = naming;
    const path = old ? await run<string>("folder_rename", { folder: old, name }) : await run<string>("folder_create", { folder: `${parent}/${name}` });
    if (path === undefined) return;
    if (old) {
      // O que a janela guarda pelo caminho muda junto: as pastas abertas e a nota aberta.
      const renamed = (p: string) => (`${p}/`.startsWith(`${old}/`) ? path + p.slice(old.length) : p);
      expand(expanded.map(renamed));
      if (current?.path.startsWith("Reuniões/")) current.path = `Reuniões/${renamed(current.path.slice(9))}`;
    }
    await refresh();
    lineage(path).slice(0, -1).forEach((f) => toggle(f, true));
    await named(path);
  }

  async function deleteFolder({ parent, old }: { parent: string; old: string }) {
    await run("folder_delete", { folder: old });
    if (error) return;
    toggle(old, false);
    await refresh();
    await named(parent);
  }

  /// Marca ou desmarca as reuniões: uma, ou todas as de uma pasta.
  function mark(list: Meta[], on: boolean) {
    const paths = list.map((n) => n.path);
    picked = [...(picked ?? []).filter((p) => !paths.includes(p)), ...(on ? paths : [])];
  }

  /// Sai da seleção e devolve o foco ao botão que a abriu.
  async function unpick() {
    picked = null;
    await tick();
    document.querySelector<HTMLElement>('[data-trigger="pick"]')?.focus();
  }

  /// Copia o contexto das reuniões marcadas, para colar num agente fora do app.
  async function copyContext() {
    const count = chosen.length;
    error = notice = "";
    const text = invoke<string>("notes_context", { paths: chosen.map((n) => n.path) });
    try {
      // A cópia começa no clique, com o texto ainda por vir: depois de um `await` o WebKit pode recusá-la.
      // E espera também o núcleo: se ele falha, o WebKitGTK copia a mensagem de erro e dá a escrita por boa.
      await Promise.all([navigator.clipboard.write([new ClipboardItem({ "text/plain": text.then((t) => new Blob([t], { type: "text/plain" })) })]), text]);
    } catch (e) {
      error = await text.then(() => `Não consegui copiar o contexto: ${e}`, String); // se foi o núcleo que falhou, vale o erro dele
      return;
    }
    await unpick();
    notice = `Contexto de ${count} ${count === 1 ? "reunião" : "reuniões"} copiado. Cole no agente e diga o que você quer.`;
  }

  /// Leva a reunião para a pasta `to`, que o núcleo cria se não existir. Devolve o caminho novo, se deu certo.
  async function place(path: string, to: string) {
    const moved = await run<string>("note_move", { path, folder: to });
    if (moved === undefined) return;
    if (current?.path === path) current.path = moved;
    await refresh();
    lineage(folderOf(moved)).forEach((f) => toggle(f, true)); // a reunião fica à vista onde caiu
    return moved;
  }

  /// "Mover para pasta", na nota aberta. Se falhar, o formulário fica aberto, com o erro à vista.
  async function move(path: string) {
    const moved = await place(path, folder);
    if (moved && current?.path === moved) await stay();
  }

  /// Onde dá para soltar uma reunião: a pasta `f`, ou fora das pastas (""). A pasta de dentro ganha da de fora.
  const target = (f: string) => ({
    ondragover(e: DragEvent) {
      if (!dragging) return;
      e.preventDefault();
      e.stopPropagation();
      over = f;
    },
    ondrop(e: DragEvent) {
      if (!dragging) return;
      e.preventDefault();
      e.stopPropagation();
      const path = dragging;
      dragging = over = null; // a linha sai do lugar, e o `dragend` dela pode não chegar
      place(path, f);
    },
  });

  /// Arrasto fora dos alvos. Arquivo solto na janela faria a webview navegar até ele.
  function stray(e: DragEvent) {
    over = null;
    if (!e.dataTransfer?.types.includes("Files")) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "none";
  }

  /// Fecha o formulário de pasta e devolve o foco ao botão que o abriu.
  async function stay() {
    moving = false;
    await tick();
    document.querySelector<HTMLElement>('[data-trigger="move"]')?.focus();
  }

  /// Gravações que ficaram sem nota. Núcleo antigo não tem o comando: trata como nenhuma.
  async function refreshPending() {
    pending = await invoke<Pending[]>("sessions_pending").catch(() => []);
  }

  async function deleteSession(name: string) {
    armed = "";
    await run("session_delete", { name });
    await refreshPending();
  }

  /// Abre a nota. Com `block` é o salto da citação: rola até a fala, acende o trecho e guarda de onde saiu.
  async function open(path: string, block?: number) {
    // Citação feita antes de a nota mudar de pasta: o nome do arquivo continua o mesmo.
    if (!notes.some((n) => n.path === path)) path = notes.find((n) => source(n.path) === source(path))?.path ?? path;
    const note = await run<Note>("note_get", { path });
    if (!note) return;
    const from = current && block !== undefined ? { path: current.path, title: current.note.title, top: article?.scrollTop ?? 0 } : null;
    const swapped = current?.path !== path;
    if (swapped && armed === "replace") armed = "";
    if (swapped) moving = false;
    lineage(folderOf(path)).forEach((f) => toggle(f, true)); // a nota aberta fica à vista na lista
    current = { path, note };
    highlight = null; // apaga antes de acender: o mesmo trecho pisca de novo
    await tick();
    const missing = block !== undefined && !note.lines.some((l) => l.id === block);
    if (missing) error = "O trecho citado não existe nesta nota.";
    origin = missing ? null : from;
    if (block !== undefined && !missing) {
      highlight = block;
      await tick();
      document.getElementById(`s${block}`)?.scrollIntoView({ block: "center", behavior: calm() ? "auto" : "smooth" });
    } else if (swapped) article?.scrollTo(0, 0);
  }

  async function goBack() {
    const from = origin;
    if (!from) return;
    await open(from.path);
    article?.scrollTo(0, from.top);
  }

  /// O foco segue a barra: quem gravou pelo teclado cai em "Pausar", não no vazio.
  async function record() {
    starting = true;
    back = "rec";
    await run("record_start");
    starting = false;
  }

  function leave(cmd: string) {
    armed = "";
    back = "idle";
    run(cmd);
  }

  /// Recebe o foco se a barra acabou de trocar para o estado `id`. Botão desabilitado deixa para o próximo.
  const returns = (id: string) => (el: HTMLElement) => {
    if (back !== id || (el as HTMLButtonElement).disabled) return;
    back = "";
    el.focus();
  };

  /// Desarma a confirmação. Se o foco estava nela, volta para o botão que a armou.
  async function disarm() {
    const was = armed;
    const inside = !!document.activeElement?.closest("[data-armed]");
    armed = "";
    await tick();
    if (inside) document.querySelector<HTMLElement>(`[data-trigger="${CSS.escape(was)}"]`)?.focus();
  }

  async function pick() {
    const path = await run<string | null>("import_pick");
    if (!path) return;
    importing = path;
    await importFile();
  }

  async function importFile() {
    sending = true;
    // O "Copiar como caminho" do Windows põe aspas em volta.
    await run("import_audio", { path: importing.trim().replace(/^(["'])(.*)\1$/, "$2") });
    if (!error) importing = "";
    sending = false;
  }

  async function reextract(path: string) {
    armed = "";
    reextracting = path;
    const renamed = await run<string>("note_reextract", { path });
    reextracting = "";
    if (!renamed) return;
    await refresh();
    if (current?.path === path) await open(renamed); // o usuário pode ter ido para outra nota
  }

  /// Marca a tarefa no arquivo da nota. Se não gravar, a caixa volta ao que estava.
  async function check(path: string, index: number, box: HTMLInputElement) {
    const note = await run<Note>("item_set_done", { path, index, done: box.checked });
    if (!note) box.checked = !box.checked;
    else if (current?.path === path) current.note = note;
  }

  const KINDS: Record<string, string> = { briefing: "Briefing de hoje", onboarding: "Configuração inicial" };

  /// Envia a pergunta digitada, um exemplo (`preset`) ou um pedido pronto (`kind`: briefing, onboarding).
  async function send(kind?: string, preset?: string) {
    const text = kind ? KINDS[kind] : (preset ?? draft.trim());
    if (!text || busy) return;
    if (!kind && !preset) draft = "";
    busy = true;
    // No primeiro uso quem abre a conversa é o Copiloto: o usuário não escreveu nada.
    if (kind !== "onboarding") chat.push({ role: "user", text });
    chat.push({ role: "assistant", text: "" });
    const reply = await run<{ text: string; ttft_ms: number | null; duration_ms: number }>("chat_send", { text, kind: kind ?? null });
    const last = chat[chat.length - 1];
    if (reply) {
      last.text = reply.text;
      refresh(); // a conversa pode ter mudado a pasta das notas ou a ordem da lista
      if (import.meta.env.DEV) last.meta = `primeiro token ${reply.ttft_ms ?? "?"} ms · total ${reply.duration_ms} ms`;
    } else if (last.text) last.text += "\n(resposta interrompida)";
    else {
      // Nada chegou: a pergunta volta para o campo, pronta para repetir.
      const restored = !kind && !draft;
      if (restored) draft = text;
      last.text = restored ? "Não consegui responder agora. A pergunta voltou para o campo." : "Não consegui responder agora.";
    }
    busy = false;
  }

  /// Enter envia; Shift+Enter quebra a linha.
  function enter(e: KeyboardEvent) {
    if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
    e.preventDefault();
    send();
  }

  /// Responde à pergunta do agente. O segredo vai direto ao núcleo; não entra no chat.
  async function answer(value: boolean | string) {
    const ask = asks.shift();
    secret = "";
    reveal = false;
    if (ask) await run("ask_reply", { id: ask.id, value });
  }

  /// Diálogo modal nativo: prende o foco e deixa o fundo inerte.
  /// `shut` só roda se o navegador fechar o diálogo por conta própria.
  const modal = (shut: () => void) => (el: HTMLDialogElement) => {
    // Quem tinha o foco o recebe de volta. O navegador só devolve sozinho se o diálogo
    // fechar ainda na página, e aqui ele sai da página junto com o estado.
    const opener = document.activeElement as HTMLElement | null;
    let ours = false;
    el.addEventListener("close", () => ours || shut());
    el.showModal();
    return () => {
      ours = true;
      el.close();
      tick().then(() => opener?.isConnected && opener.focus());
    };
  };

  /// Esc fecha só a camada de cima: pergunta, Ajustes, confirmação armada, nome de pasta na lista, formulário de pasta, seleção, destaque. Tecla segurada não fecha duas.
  function escape(e: KeyboardEvent) {
    if (e.key !== "Escape") return;
    if (asks.length || config) e.preventDefault(); // quem fecha o diálogo é esta função, não o navegador
    if (e.repeat || e.isComposing) return;
    if (asks.length) answer(false);
    else if (config) config = null;
    else if (armed) disarm();
    else if (naming) named();
    else if (moving) stay();
    else if (picked && !query) unpick(); // com busca digitada, o Esc é dela
    else highlight = origin = null;
  }

  async function saveConfig() {
    if (!config) return;
    config.glossary = glossary.split(",").map((s) => s.trim()).filter(Boolean);
    const saved = config.hotkey_record;
    const warnings = await run<string[]>("config_set", { config });
    if (error) return; // mantém o formulário aberto com o erro visível
    config = null;
    hotkey = saved;
    await refresh();
    if (warnings?.length) notice = `Ajustes salvos. Aviso: ${warnings.join("; ")}`;
  }

  // A confirmação de descarte não sobrevive à gravação, e nenhuma fica armada esquecida.
  $effect(() => {
    if (!recording && armed === "discard") armed = "";
  });
  // A onda de uma gravação não aparece na seguinte.
  $effect(() => {
    if (!recording) wave = still();
  });
  $effect(() => {
    if (!armed) return;
    const timer = setTimeout(disarm, ARM_MS);
    return () => clearTimeout(timer);
  });

  // O aviso de "gerando a nota" segura o foco de quem parou pelo teclado. Antes de ele sair da tela
  // (`pre`: o DOM ainda não mudou), o foco é prometido ao botão de gravar.
  $effect.pre(() => {
    if (working || !document.activeElement?.classList.contains("working")) return;
    tick().then(() => document.querySelector<HTMLElement>("button.record")?.focus());
  });

  // Busca nas notas enquanto digita; resposta de uma consulta antiga não substitui a atual.
  $effect(() => {
    const q = query.trim();
    if (!q) {
      hits = null;
      return;
    }
    const timer = setTimeout(async () => {
      const found = await invoke<Hit[]>("notes_search", { query: q }).catch((e) => ((error = String(e)), []));
      if (q === query.trim()) hits = found;
    }, 200);
    return () => clearTimeout(timer);
  });

  // Parar o arrasto sobre uma pasta fechada a abre, para alcançar as de dentro.
  $effect(() => {
    const f = over;
    if (!f) return;
    const timer = setTimeout(() => toggle(f, true), 700);
    return () => clearTimeout(timer);
  });

  // Acompanha o texto novo do chat, medindo antes de o DOM mudar; quem subiu para reler fica onde está.
  $effect.pre(() => {
    void chat[chat.length - 1]?.text;
    if (!messages || messages.scrollHeight - messages.scrollTop - messages.clientHeight > 80) return;
    tick().then(() => messages?.scrollTo(0, messages.scrollHeight));
  });

  onMount(() => {
    const off = [
      listen<Status>("status", async (e) => {
        const { note } = e.payload;
        applyStatus(e.payload);
        if (status.state === "idle" || status.state === "error") refreshPending();
        if (note) {
          await refresh();
          await open(note);
          if (current?.path === note) notice = `Nota pronta: ${current.note.title}`;
        }
      }),
      listen<number[]>("levels", (e) => {
        if (status.state !== "recording") return; // em pausa a onda fica parada
        wave = wave.map((w, i) => [...w.slice(1), Math.min(1, e.payload[i] * 8)]);
        // A fita desliza um passo em vez de saltar; quem pediu menos movimento vê só o passo.
        if (!matchMedia("(prefers-reduced-motion: reduce)").matches) for (const s of strips) s?.animate({ transform: ["translateX(3px)", "none"] }, 150);
      }),
      listen<Ask>("ask", (e) => asks.some((a) => a.id === e.payload.id) || asks.push(e.payload)),
      listen<{ id: number }>("ask-expired", (e) => {
        if (asks[0]?.id === e.payload.id) secret = "";
        asks = asks.filter((a) => a.id !== e.payload.id);
        error = "A pergunta do Copiloto expirou sem resposta. Peça de novo no chat.";
      }),
      // Citação clicada no painel flutuante.
      listen<{ path: string; block: number | null }>("open-note", (e) => open(e.payload.path, e.payload.block ?? undefined)),
      listen<{ text: string }>("chat-delta", (e) => {
        const last = chat[chat.length - 1];
        if (busy && last?.role === "assistant") last.text += e.payload.text;
      }),
    ];
    // Roda a cada abertura da janela; sem rede ou sem versão nova, não aparece nada.
    invoke<string | null>("update_check").then((version) => (update = version ?? ""), () => {});
    run<Status>("status").then((s) => s && applyStatus(s));
    run<Ask[]>("asks_pending").then((pending) => pending?.forEach((a) => asks.some((x) => x.id === a.id) || asks.push(a)));
    run<Config>("config_get").then((c) => {
      if (!c) return;
      hotkey = c.hotkey_record;
      // Primeiro uso: o Copiloto conduz a configuração pelo chat, que precisa estar à vista.
      if (!c.onboarded) {
        chatOpen = true;
        send("onboarding");
      }
    });
    refresh();
    refreshPending();
    const timer = setInterval(() => {
      if (status.state === "recording") elapsed += 1;
      else if (!recording) elapsed = 0;
    }, 1000);
    return () => {
      clearInterval(timer);
      off.forEach((p) => p.then((f) => f()));
    };
  });
</script>

<svelte:window onkeydown={escape} ondragover={stray} ondrop={stray} bind:innerWidth />

<!-- Texto do agente: negrito e citações clicáveis, sem HTML cru. Numa linha só: espaço do template viraria espaço antes da pontuação. -->
{#snippet rich(text: string)}
  {#each parts(text) as p}{#if p.cite}{const c = $derived(p.cite)}<button class="cite" aria-label="Abrir a origem em {source(c.path)}" title={source(c.path)} onclick={() => open(c.path, c.block)}>origem</button>{:else if p.bold}<strong>{p.bold}</strong>{:else}{p.text}{/if}{/each}
{/snippet}

<!-- A divisória entre duas colunas: arrasta-se com o ponteiro ou, com o foco nela, com as setas. `grow`: a seta que alarga. -->
{#snippet split(side: "nav" | "chat", label: string, width: number, min: number, max: number, grow: string)}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class={["split", side]}
    style="{side === 'nav' ? 'left' : 'right'}: {width}px"
    role="separator"
    tabindex="0"
    aria-orientation="vertical"
    aria-label={label}
    aria-valuenow={width}
    aria-valuemin={min}
    aria-valuemax={max}
    title="Arraste para mudar a largura. Dois cliques voltam ao padrão."
    onmousedown={(e) => e.preventDefault() /* senão o arrasto seleciona o texto das colunas */}
    onpointerdown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
    onpointermove={(e) => e.currentTarget.hasPointerCapture(e.pointerId) && resize(side, side === "nav" ? e.clientX : innerWidth - e.clientX)}
    ondblclick={() => resize(side)}
    onkeydown={(e) => {
      if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
      e.preventDefault();
      resize(side, width + (e.key === grow ? 16 : -16));
    }}
  ></div>
{/snippet}

<!-- O nome de uma pasta, digitado no lugar dela na lista. Apagar só aparece na pasta vazia. -->
{#snippet nameForm(at: { parent: string; old: string; name: string })}
  <form
    class="naming"
    onsubmit={(e) => {
      e.preventDefault();
      saveFolder();
    }}
  >
    <input bind:value={at.name} placeholder="Nome da pasta" aria-label={at.old ? `Novo nome da pasta ${at.old}` : at.parent ? `Nova pasta em ${at.parent}` : "Nova pasta"} {@attach (el) => (el.focus(), el.select())} />
    <button class="small" disabled={!at.name.trim()}>{at.old ? "Salvar" : "Criar"}</button>
    <button type="button" class="small" onclick={() => named()}>Cancelar</button>
    {#if at.old && !inside(at.old).length && !folders.some((f) => f.startsWith(`${at.old}/`))}
      <button type="button" class="small" onclick={() => deleteFolder(at)}>Apagar pasta</button>
    {/if}
  </form>
{/snippet}

<!-- Um nível da lista: as subpastas, em ordem alfabética, e depois as reuniões, na ordem escolhida nos Ajustes. -->
{#snippet level(parent: string)}
  {#if naming && !naming.old && naming.parent === parent}<li>{@render nameForm(naming)}</li>{/if}
  {#each folders.filter((f) => f.slice(0, Math.max(0, f.lastIndexOf("/"))) === parent) as f (f)}
    {const all = $derived(inside(f))}
    <li class={{ over: over === f }} {...target(f)}>
      <!-- Fora do `summary`: dentro dele o leitor de tela pode não anunciar a caixa nem os botões. -->
      {#if picked}
        {const count = $derived(all.filter((n) => picked?.includes(n.path)).length)}
        <input type="checkbox" disabled={!all.length} checked={count > 0 && count === all.length} indeterminate={count > 0 && count < all.length} aria-label="Pasta {f}" onchange={(e) => mark(all, e.currentTarget.checked)} />
      {:else if naming?.old === f}
        {@render nameForm(naming)}
      {:else if onDisk.includes(f) && !dragging}
        <div class="tools">
          <button class="icon add" aria-label="Nova pasta em {f}" title="Nova pasta aqui dentro" onclick={() => nameFolder(f)}></button>
          <button class="icon edit" aria-label="Renomear a pasta {f}" title={movable ? "Renomear a pasta" : "Espere a nota em andamento ficar pronta"} disabled={!movable} onclick={() => nameFolder(parent, f)}></button>
        </div>
      {/if}
      <details open={expanded.includes(f)} ontoggle={(e) => toggle(f, e.currentTarget.open)}>
        <summary data-folder={f} hidden={naming?.old === f}>{f.split("/").pop()} <small>{all.length}</small></summary>
        <ul>{@render level(f)}</ul>
      </details>
    </li>
  {/each}
  {#each notes.filter((n) => folderOf(n.path) === parent) as n (n.path)}
    <!-- O estado muda depois do `dragstart`: mexer na página dentro dele cancela o arrasto no Chromium. -->
    <li
      class={{ dragging: dragging === n.path }}
      draggable={movable && !picked}
      ondragstart={(e) => {
        e.dataTransfer!.effectAllowed = "move";
        e.dataTransfer!.setData("text/plain", n.title);
        setTimeout(() => (dragging = n.path));
      }}
      ondragend={() => (dragging = over = null)}
    >
      {#if picked}
        <label class="row"><input type="checkbox" checked={picked.includes(n.path)} onchange={(e) => mark([n], e.currentTarget.checked)} /><small>{day(n.date)} · {n.start}</small>{n.title}</label>
      {:else}
        <button class="row" aria-current={current?.path === n.path ? "true" : undefined} onclick={() => open(n.path)}><small>{day(n.date)} · {n.start}</small>{n.title}</button>
      {/if}
    </li>
  {/each}
{/snippet}

<!-- Confirmação em dois cliques, sem diálogo nativo da webview.
     "Manter" ocupa o lugar do gatilho: um duplo clique não apaga nada. -->
{#snippet confirm(label: string, act: () => void, off = false, small = false)}
  <span class="armed" data-armed>
    <button class={["keep", { small }]} onclick={disarm} {@attach focus}>Manter</button>
    <button class={["danger", { small }]} disabled={off} onclick={act}>{label}</button>
  </span>
{/snippet}

<Splash />

<header class={{ deciding: armed === "discard" }}>
  {#if recording}
    {const paused = $derived(status.state === "paused")}
    <span class={["dot", paused ? "paused" : "live"]} aria-hidden="true"></span>
    <strong>{LABEL[status.state]}</strong>
    <span class="timer">{clock(elapsed)}</span>
    <div class={["levels", { paused }]}>
      {#each LEVELS as [who, label], i}
        <div class="level" role="meter" aria-label={label} title={label} aria-valuemin="0" aria-valuemax="1" aria-valuenow={+wave[i][BARS - 1].toFixed(2)}>
          <span aria-hidden="true">{who}</span>
          <div class="wave"><div bind:this={strips[i]}>{#each wave[i] as v}<i style:height="{v * 100}%"></i>{/each}</div></div>
        </div>
      {/each}
    </div>
    <!-- Em pausa, a ação que importa é voltar a gravar. -->
    <button class={{ primary: paused }} {@attach returns("rec")} onclick={() => run("record_pause", { paused: !paused })}>{paused ? "Retomar" : "Pausar"}</button>
    <button class={{ primary: !paused }} title={hotkey && `Atalho: ${hotkey}`} onclick={() => leave("record_stop")}>Parar e gerar nota</button>
    {#if armed === "discard"}
      {@render confirm("Apagar o áudio", () => leave("record_discard"))}
    {:else}
      <button data-trigger="discard" onclick={() => (armed = "discard")}>Descartar</button>
    {/if}
  {:else}
    <button class="record primary" disabled={working || starting} title={hotkey && `Atalho: ${hotkey}`} {@attach returns("idle")} onclick={record}><span class="dot" aria-hidden="true"></span>{starting ? "Iniciando…" : "Gravar reunião"}</button>
    {#if working}
      <span class="working" tabindex="-1" {@attach returns("idle")}><Busy />{LABEL[status.state]}</span>
    {:else}
      <span class={["state", { error: status.state === "error" }]}>{LABEL[status.state] ?? status.state}</span>
    {/if}
  {/if}
  <span class="grow"></span>
  <button class="aux" aria-expanded={chatVisible} aria-controls="copilot" onclick={() => (chatOpen = !chatVisible)}>Copiloto</button>
  <button
    class="aux"
    onclick={async () => {
      config = (await run<Config>("config_get")) ?? null;
      glossary = config?.glossary.join(", ") ?? "";
    }}>Ajustes</button>
</header>

<!-- O estado da gravação, para leitor de tela: a barra troca de conteúdo sem avisar. -->
<p class="sr-only" role="status">{LABEL[status.state] ?? status.state}</p>

{#if error || notice || status.message}
  {const bad = $derived(!!error || (!notice && status.state === "error"))}
  <p class={["banner", { error: bad }]} role={bad ? "alert" : "status"}>
    <span>{#if bad}<strong>Erro:</strong>{" "}{/if}{error || notice || status.message}</span>
    {#if error || notice}<button class="small" onclick={() => (error = notice = "")}>Fechar</button>{/if}
  </p>
{/if}

{#if update}
  <p class="banner" role="status">
    {#if updating}
      <span class="working"><Busy />Baixando a versão {update}. O app reabre sozinho quando terminar.</span>
    {:else}
      <span>Saiu a versão {update} do Copilot.</span>
      <button class="small primary" onclick={installUpdate}>Atualizar agora</button>
      <button class="small" onclick={() => (update = "")}>Depois</button>
    {/if}
  </p>
{/if}

<main style:grid-template-columns="{navWidth}px minmax(0, 1fr) {chatVisible ? `${chatWidth}px` : ''}">
  <nav aria-label="Reuniões">
    <input class="search" type="search" bind:value={query} placeholder="Buscar nas reuniões" aria-label="Buscar nas reuniões" />
    <!-- Fora do `if` da busca: a seleção não some enquanto se procura outra reunião. -->
    <div class={["head", { over: over === "" }]} {...target("")}>
      <h2>{dragging ? "Soltar fora das pastas" : hits ? "Resultados" : "Reuniões"}</h2>
      {#if !dragging && !picked && !hits}
        <button class="icon add" data-trigger="folder" aria-label="Nova pasta" title="Nova pasta" onclick={() => nameFolder("")}></button>
      {/if}
      {#if !dragging && (picked || (notes.length && !hits))}
        <button class="small" data-trigger="pick" title={picked ? undefined : "Marcar reuniões e pastas para copiar o contexto"} onclick={() => (picked ? unpick() : ((picked = []), (naming = null)))}>{picked ? "Cancelar" : "Selecionar"}</button>
      {/if}
      {#if picked}
        <button class="copy" disabled={!chosen.length} onclick={copyContext}>Copiar contexto{chosen.length ? ` (${chosen.length})` : ""}</button>
      {/if}
    </div>
    {#if hits}
      <ul>
        {#each hits as h}
          <li>
            <button class="row" onclick={() => open(h.path, h.block ?? undefined)}><small>{day(h.date)} · {h.title}</small>{h.text}</button>
          </li>
        {:else}
          <li class="empty">Nada encontrado para “{query.trim()}”.</li>
        {/each}
      </ul>
    {:else}
      <ul class={{ picking: picked }} {...target("")}>
        {@render level("")}
        {#if !notes.length}
          <li class="empty">{unreadable ? "Não consegui ler a pasta das notas. Confira o caminho em Ajustes." : "Nenhuma nota ainda. Grave uma reunião para começar."}</li>
        {/if}
      </ul>
      {#if pending.length}
        <h2>Gravações sem nota</h2>
        {#each pending as p (p.name)}
          <div class="pending">
            <small>{day(p.started.slice(0, 10))} · {p.started.slice(11)} · {p.minutes} min</small>
            <button class="small" disabled={recording || working} onclick={() => run("session_reprocess", { name: p.name })}>Gerar nota</button>
            {#if armed === `delete:${p.name}`}
              {@render confirm("Apagar o áudio", () => deleteSession(p.name), working, true)}
            {:else}
              <button class="small" disabled={working} data-trigger="delete:{p.name}" onclick={() => (armed = `delete:${p.name}`)}>Apagar</button>
            {/if}
          </div>
        {/each}
      {/if}
      <form
        class="import"
        onsubmit={(e) => {
          e.preventDefault();
          importFile();
        }}
      >
        <h2>Importar gravação</h2>
        <button type="button" class="pick" disabled={recording || working || sending} onclick={pick}>Escolher arquivo…</button>
        <input bind:value={importing} placeholder="ou cole o caminho do arquivo" aria-label="Caminho do arquivo de áudio ou vídeo" />
        {#if importing.trim()}<button disabled={recording || working || sending}>Importar</button>{/if}
      </form>
    {/if}
  </nav>
  {@render split("nav", "Largura da lista de reuniões", navWidth, 180, navMax, "ArrowRight")}

  <!-- O destaque do salto apaga sozinho; o fim da animação sobe das falas até aqui. -->
  <article bind:this={article} onanimationend={() => (highlight = null)}>
    {#if origin}
      <button class="back small" onclick={goBack}>{origin.path === current?.path ? "Voltar ao ponto anterior" : `Voltar para “${origin.title}”`}</button>
    {/if}
    {#if current}
      {const note = $derived(current.note)}
      {const path = $derived(current.path)}
      {const long = $derived(note.duration_min >= 60)}
      <h1>{note.title}</h1>
      <p class="meta">{day(note.date)} · {note.start} · {note.duration_min} min</p>
      <div class="actions">
        <button class="small" onclick={() => run("note_open", { path, obsidian: true })}>Abrir no Obsidian</button>
        <button class="small" onclick={() => run("note_open", { path, obsidian: false })}>Abrir arquivo</button>
        <button
          class="small"
          data-trigger="move"
          aria-expanded={moving}
          disabled={working || reextracting === path}
          onclick={() => {
            moving = !moving;
            folder = folderOf(path);
          }}>Mover para pasta</button>
        <button class="small" data-trigger="replace" disabled={working || !!reextracting || armed === "replace"} onclick={() => (armed = "replace")}>{reextracting === path ? "Gerando…" : "Gerar de novo"}</button>
      </div>
      {#if moving}
        <form
          class="confirm"
          onsubmit={(e) => {
            e.preventDefault();
            move(path);
          }}
        >
          <label class="field"><span>Pasta</span><input bind:value={folder} placeholder="Projeto/Fase 0" {@attach focus} /><small>A pasta que não existir é criada. Use / para subpastas. Em branco, a reunião fica fora de pastas.</small></label>
          {#if folders.length}
            <div class="picks" role="group" aria-label="Pastas que já existem">
              {#each folders as f}<button type="button" class="small" aria-pressed={folder === f} onclick={() => (folder = f)}>{f}</button>{/each}
            </div>
          {/if}
          <button type="button" class="small" onclick={stay}>Cancelar</button>
          <button class="small" disabled={working || reextracting === path}>Mover</button>
        </form>
      {/if}
      {#if armed === "replace"}
        <div class="confirm">
          <p>Gerar de novo substitui o resumo e os itens. Seções que você escreveu à mão no arquivo são removidas; uma cópia fica guardada.</p>
          {@render confirm("Substituir", () => reextract(path), working || !!reextracting, true)}
        </div>
      {/if}
      {#if note.summary}
        <h2>Resumo</h2>
        <p>{note.summary}</p>
      {/if}
      {#each SECTIONS as [kind, title]}
        {const items = $derived(note.items.map((item, index) => ({ item, index })).filter((x) => x.item.kind === kind))}
        {const checkable = $derived(CHECKABLE.includes(kind))}
        {#if items.length}
          <h2>{title}</h2>
          <ul class={{ checks: checkable }}>
            {#each items as { item, index }}
              <li class={{ done: item.done }}>
                {#if checkable}<input type="checkbox" checked={item.done} aria-label={item.text} onchange={(e) => check(path, index, e.currentTarget)} />{/if}
                <span>
                  <span class="text">{item.text}</span>
                  {#if item.owner}<span class="tag">{item.owner}</span>{/if}
                  {#if item.due}<span class="tag">até {day(item.due)}</span>{/if}
                  {#each item.sources as s}
                    {const at = $derived(stamp(note.lines.find((l) => l.id === s)?.secs ?? 0, long))}
                    <button class="cite" aria-label="Ver a fala de origem em {at}" title="Ver a fala de origem" onclick={() => open(path, s)}>{at}</button>
                  {/each}
                </span>
              </li>
            {/each}
          </ul>
        {/if}
      {/each}
      {#if note.actions?.length}
        <h2>Ações do Copiloto</h2>
        {#each note.actions as a}
          <p class="line agent"><time>{stamp(a.secs, long)}</time> <strong>{a.kind}</strong> {@render rich(a.text)}</p>
        {/each}
      {/if}
      {#if note.screens?.length}
        <h2>Contexto de tela</h2>
        {#each note.screens as s}
          <p class="line"><time>{stamp(s.secs, long)}</time> {s.text}</p>
        {/each}
      {/if}
      <h2>Transcrição</h2>
      {#each note.lines as line (line.id)}
        <p class={["line", { hit: highlight === line.id }]} id="s{line.id}">
          <time>{stamp(line.secs, long)}</time> <strong class={{ me: line.speaker === "Eu" }}>{line.speaker}</strong>
          {line.text}
        </p>
      {/each}
    {:else if notes.length}
      <h1>Nenhuma reunião aberta</h1>
      <p class="empty">Escolha uma reunião na lista ou pergunte ao Copiloto.</p>
    {:else}
      <h1>Comece por uma gravação</h1>
      <ol>
        <li><strong>Grave a reunião.</strong> Use “Gravar reunião”{hotkey ? ` ou ${hotkey}` : ""}. O app ouve o microfone e o áudio do sistema.</li>
        <li><strong>Pare e receba a nota.</strong> Resumo, decisões, tarefas e a transcrição, em Markdown na sua pasta.</li>
        <li><strong>Pergunte ao Copiloto.</strong> Cada resposta aponta a fala de origem.</li>
      </ol>
      <p class="empty">O áudio fica neste computador: a transcrição é feita aqui.</p>
    {/if}
  </article>

  {#if chatVisible}{@render split("chat", "Largura do Copiloto", chatWidth, 300, chatMax, "ArrowLeft")}{/if}
  <aside id="copilot" aria-label="Copiloto" hidden={!chatVisible}>
    <div class="head">
      <h2>Copiloto</h2>
      <button class="small" disabled={busy} onclick={() => send("briefing")}>Briefing de hoje</button>
    </div>
    <!-- Ocupada enquanto a resposta chega: o leitor de tela anuncia o texto pronto, não cada pedaço. -->
    <div class="messages" bind:this={messages} aria-live="polite" aria-busy={busy}>
      {#each chat as m}
        <div class="msg {m.role}"><span class="sr-only">{m.role === "user" ? "Você:" : "Copiloto:"}</span>{@render rich(m.text)}{#if !m.text && busy}<em><Busy /> consultando as notas…</em>{/if}{#if m.meta}<small>{m.meta}</small>{/if}</div>
      {:else}
        <p class="empty">Pergunte sobre as suas reuniões. Por exemplo:</p>
        <div class="suggest">
          {#each EXAMPLES as q}<button onclick={() => send(undefined, q)}>{q}</button>{/each}
        </div>
      {/each}
    </div>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        send();
      }}
    >
      <textarea rows="2" bind:value={draft} disabled={asks.length > 0} placeholder="Pergunte ou peça um ajuste" aria-label="Pergunta ao Copiloto" onkeydown={enter}></textarea>
      {#if busy}<button type="button" onclick={() => run("chat_interrupt")}>Parar</button>{/if}
      <button class="primary" disabled={busy || !draft.trim()}>Enviar</button>
    </form>
  </aside>
</main>

{#if config}
  <dialog aria-labelledby="settings-title" {@attach modal(() => (config = null))} oncancel={(e) => e.preventDefault()}>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        saveConfig();
      }}
    >
      <h2 id="settings-title">Ajustes</h2>
      <div class="body">
        <fieldset>
          <legend>Notas</legend>
          <!-- svelte-ignore a11y_autofocus -->
          <label class="field"><span>Pasta das notas</span><input bind:value={config.notes_dir} autofocus /><small>Pode ficar dentro do seu vault do Obsidian.</small></label>
          <label class="field">
            <span>Ordem das reuniões</span>
            <select bind:value={config.oldest_first}>
              <option value={false}>Mais recentes primeiro</option>
              <option value={true}>Mais antigas primeiro</option>
            </select>
          </label>
          <label class="field"><span>Glossário</span><input bind:value={glossary} /><small>Nomes, projetos e siglas que a transcrição erra, separados por vírgula.</small></label>
          <label class="field"><span>Apagar o áudio bruto depois de (dias)</span><input type="number" min="0" bind:value={config.audio_retention_days} /></label>
        </fieldset>
        <fieldset>
          <legend>Durante a reunião</legend>
          <label class="check"><input type="checkbox" bind:checked={config.live_transcription} /><span>Transcrever durante a reunião<small>Necessário para “Sugerir resposta” e “Explicar tela”.</small></span></label>
          <label class="check"><input type="checkbox" bind:checked={config.panel_hidden_from_share} /><span>Esconder o painel do compartilhamento de tela<small>Só no Windows.</small></span></label>
          <label class="check"><input type="checkbox" bind:checked={config.screen_context} disabled={!config.live_transcription} /><span>Usar a tela como contexto<small>Durante a gravação, captura a tela a cada intervalo e guarda só uma descrição em texto do que mudou.{config.live_transcription ? "" : " Precisa da transcrição durante a reunião."}</small></span></label>
          <label class="field"><span>Intervalo entre capturas de tela (segundos)</span><input type="number" min="5" bind:value={config.screen_interval_secs} disabled={!config.screen_context} /></label>
        </fieldset>
        <fieldset>
          <legend>Atalhos</legend>
          <div class="cols">
            <label class="field"><span>Gravar e parar</span><input bind:value={config.hotkey_record} /></label>
            <label class="field"><span>Sugerir resposta</span><input bind:value={config.hotkey_suggest} /></label>
            <label class="field"><span>Explicar tela</span><input bind:value={config.hotkey_explain} /></label>
          </div>
          <p class="hint">Exemplo: Ctrl+Shift+F8.</p>
        </fieldset>
        {#if config.trusted_tools.length}
          <fieldset>
            <legend>Ferramentas sempre permitidas</legend>
            <ul class="tools">
              {#each config.trusted_tools as tool}
                <li><span>{tool.replace(/^mcp__/, "").replace("__", " · ")}</span><button type="button" class="small" onclick={() => config && (config.trusted_tools = config.trusted_tools.filter((t) => t !== tool))}>Revogar</button></li>
              {/each}
            </ul>
            <p class="hint">O Copiloto usa estas sem perguntar. A revogação vale ao salvar.</p>
          </fieldset>
        {/if}
        <details>
          <summary>Modelos</summary>
          {#each MODEL_FIELDS as [label, key]}
            <label class="field"><span>{label}</span><input bind:value={config[key]} /></label>
            <div class="picks" role="group" aria-label="Sugestões para {label}">
              {#each MODELS as m}<button type="button" class="small" aria-pressed={config[key] === m} onclick={() => config && (config[key] = m)}>{m}</button>{/each}
            </div>
          {/each}
          <label class="field">
            <span>Modelo de transcrição</span>
            <select bind:value={config.stt_model}>
              {#each STT as [m, label]}<option value={m}>{label}</option>{/each}
            </select>
            <small>O Parakeet às vezes escreve em inglês o que foi dito em português. Trocar de modelo baixa o novo.</small>
          </label>
        </details>
      </div>
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      <footer>
        <button type="button" onclick={() => (config = null)}>Cancelar</button>
        <button class="primary">Salvar</button>
      </footer>
    </form>
  </dialog>
{/if}

<!-- Depois dos Ajustes: aberta por último, a pergunta fica por cima quando os dois estão abertos. -->
{#if asks.length}
  {const ask = $derived(asks[0])}
  <!-- A chave recria o diálogo a cada pergunta, para o foco valer também na seguinte. -->
  {#key ask.id}
    <dialog aria-labelledby="ask-title" {@attach modal(() => answer(false))} oncancel={(e) => e.preventDefault()}>
      <form
        onsubmit={(e) => {
          e.preventDefault();
          answer(ask.kind === "secret" ? secret : true);
        }}
      >
        <h2 id="ask-title">{ask.title}</h2>
        <div class="body">
          {#if asks.length > 1}<p class="hint">Pergunta 1 de {asks.length}</p>{/if}
          {#each ask.lines as line}<p class="change">{line}</p>{/each}
          {#if ask.kind === "secret"}
            <!-- svelte-ignore a11y_autofocus -->
            <label class="field"><span>Valor</span><input type={reveal ? "text" : "password"} autocomplete="off" bind:value={secret} autofocus /><small>Não aparece na conversa nem é enviado ao modelo.</small></label>
            <label class="check"><input type="checkbox" bind:checked={reveal} /><span>Mostrar o valor</span></label>
          {/if}
          {#if ask.allow_always}<p class="hint">“Sempre permitir” vale para esta ferramenta até você revogar em Ajustes.</p>{/if}
        </div>
        {#if error}<p class="error" role="alert">{error}</p>{/if}
        <footer>
          <!-- svelte-ignore a11y_autofocus -->
          <button type="button" autofocus={ask.kind !== "secret"} onclick={() => answer(false)}>Cancelar</button>
          {#if ask.allow_always}<button type="button" onclick={() => answer("always")}>Sempre permitir esta ferramenta</button>{/if}
          <button class="primary" disabled={ask.kind === "secret" && !secret}>{ask.kind === "secret" ? "Guardar" : "Confirmar"}</button>
        </footer>
      </form>
    </dialog>
  {/key}
{/if}
