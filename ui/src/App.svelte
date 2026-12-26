<!-- Janela principal: gravação, notas e chat. -->
<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount, tick } from "svelte";
  import { parts } from "./text";

  type Status = { state: string; message: string | null; note: string | null; elapsed_secs?: number };
  type Item = { kind: string; text: string; owner: string | null; due: string | null; done: boolean; sources: number[] };
  type Line = { id: number; secs: number; speaker: string; text: string };
  type Action = { secs: number; kind: string; text: string; image: string | null };
  type Screen = { secs: number; text: string };
  type Note = { title: string; date: string; start: string; duration_min: number; summary: string; items: Item[]; lines: Line[]; actions?: Action[]; screens?: Screen[] };
  type Meta = { path: string; date: string; start: string; title: string };
  type Pending = { name: string; started: string; minutes: number }; // started: AAAA-MM-DD HH:MM
  type Config = { notes_dir: string; model_quality: string; model_live: string; stt_model: string; glossary: string[]; audio_retention_days: number; live_transcription: boolean; hotkey_record: string; hotkey_suggest: string; hotkey_explain: string; panel_hidden_from_share: boolean; screen_context: boolean; screen_interval_secs: number; connectors: unknown[]; claude_connectors: boolean; trusted_tools: string[]; onboarded: boolean };
  /// Pergunta do agente que só o usuário responde: confirmação ou campo seguro.
  type Ask = { id: number; kind: "confirm" | "secret"; title: string; lines: string[]; allow_always?: boolean };
  type Message = { role: "user" | "assistant"; text: string; meta?: string };

  const SECTIONS = [
    ["decision", "Decisões"],
    ["task", "Tarefas"],
    ["pending", "Pendências de terceiros"],
    ["question", "Dúvidas em aberto"],
  ] as const;
  const LABEL: Record<string, string> = {
    idle: "Pronto",
    recording: "Gravando",
    paused: "Pausado",
    transcribing: "Transcrevendo…",
    extracting: "Extraindo resumo e tarefas…",
    discarding: "Descartando…",
    error: "Erro",
  };

  let status = $state<Status>({ state: "idle", message: null, note: null });
  let levels = $state([0, 0]);
  let elapsed = $state(0);
  let notes = $state<Meta[]>([]);
  let unreadable = $state(false); // a pasta das notas não abriu: diferente de vazia
  let current = $state<{ path: string; note: Note } | null>(null);
  let highlight = $state<number | null>(null);
  let chat = $state<Message[]>([]);
  let messages = $state<HTMLElement>();
  let draft = $state("");
  let busy = $state(false);
  let config = $state<Config | null>(null);
  let glossary = $state("");
  let error = $state("");
  let notice = $state(""); // aviso que não é erro; some no próximo comando ou status
  let asks = $state<Ask[]>([]);
  let secret = $state("");
  let importing = $state("");
  let discarding = $state(false);
  let pending = $state<Pending[]>([]);
  let deleting = $state(""); // gravação sem nota com "Apagar" armado
  let starting = $state(false);
  let sending = $state(false); // importação em andamento
  let replacing = $state(false); // "Extrair de novo" esperando a confirmação
  let reextracting = $state(""); // caminho da nota sendo extraída de novo

  const recording = $derived(status.state === "recording" || status.state === "paused");
  const working = $derived(["transcribing", "extracting", "discarding"].includes(status.state));
  const clock = (s: number) => [s / 3600, (s / 60) % 60, s % 60].map((n) => String(Math.floor(n)).padStart(2, "0")).join(":");
  const day = (iso: string) => iso.split("-").reverse().join("/");

  /// Roda um comando do núcleo e mostra o erro em vez de engolir.
  async function run<T>(cmd: string, args?: Record<string, unknown>): Promise<T | undefined> {
    try {
      error = notice = "";
      return await invoke<T>(cmd, args);
    } catch (e) {
      error = String(e);
    }
  }

  /// O núcleo sabe quanto já foi gravado; o contador da janela só preenche entre um status e outro.
  function applyStatus(s: Status) {
    status = s;
    notice = "";
    if (typeof s.elapsed_secs === "number") elapsed = s.elapsed_secs;
  }

  async function refresh() {
    const list = await run<Meta[]>("notes_list");
    unreadable = !list;
    notes = list ?? [];
  }

  /// Gravações que ficaram sem nota. Núcleo antigo não tem o comando: trata como nenhuma.
  async function refreshPending() {
    pending = await invoke<Pending[]>("sessions_pending").catch(() => []);
  }

  async function deleteSession(name: string) {
    deleting = "";
    await run("session_delete", { name });
    await refreshPending();
  }

  async function open(path: string, block?: number) {
    const note = await run<Note>("note_get", { path });
    if (!note) return;
    if (current?.path !== path) replacing = false;
    current = { path, note };
    const missing = block !== undefined && !note.lines.some((l) => l.id === block);
    highlight = missing ? null : (block ?? null);
    if (missing) error = "O trecho citado não existe nesta nota.";
    await tick();
    if (highlight !== null) document.getElementById(`s${block}`)?.scrollIntoView({ block: "center", behavior: "smooth" });
  }

  async function record() {
    starting = true;
    await run("record_start");
    starting = false;
  }

  async function importFile() {
    sending = true;
    // O "Copiar como caminho" do Windows põe aspas em volta.
    await run("import_audio", { path: importing.trim().replace(/^(["'])(.*)\1$/, "$2") });
    if (!error) importing = "";
    sending = false;
  }

  async function reextract(path: string) {
    replacing = false;
    reextracting = path;
    const renamed = await run<string>("note_reextract", { path });
    reextracting = "";
    if (!renamed) return;
    await refresh();
    if (current?.path === path) await open(renamed); // o usuário pode ter ido para outra nota
  }

  const KINDS: Record<string, string> = { briefing: "Briefing de hoje", onboarding: "Configuração inicial" };

  /// Envia a pergunta digitada ou um pedido pronto (`kind`: briefing, onboarding).
  async function send(kind?: string) {
    const text = kind ? KINDS[kind] : draft.trim();
    if (!text || busy) return;
    if (!kind) draft = "";
    busy = true;
    chat.push({ role: "user", text }, { role: "assistant", text: "" });
    const reply = await run<{ text: string; ttft_ms: number | null; duration_ms: number }>("chat_send", { text, kind: kind ?? null });
    const last = chat[chat.length - 1];
    if (reply) {
      last.text = reply.text;
      if (import.meta.env.DEV) last.meta = `primeiro token ${reply.ttft_ms ?? "?"} ms · total ${reply.duration_ms} ms`;
    } else last.text = last.text ? `${last.text}\n(resposta interrompida)` : "Não consegui responder agora.";
    busy = false;
  }

  /// Responde à pergunta do agente. O segredo vai direto ao núcleo; não entra no chat.
  async function answer(value: boolean | string) {
    const ask = asks.shift();
    secret = "";
    if (ask) await run("ask_reply", { id: ask.id, value });
  }

  const focus = (el: HTMLElement) => el.focus();

  /// Esc fecha só o diálogo de cima; tecla segurada não fecha os dois.
  function escape(e: KeyboardEvent) {
    if (e.key !== "Escape" || e.repeat || e.isComposing) return;
    if (asks.length) answer(false);
    else config = null;
  }

  async function saveConfig() {
    if (!config) return;
    config.glossary = glossary.split(",").map((s) => s.trim()).filter(Boolean);
    const warnings = await run<string[]>("config_set", { config });
    if (error) return; // mantém o formulário aberto com o erro visível
    config = null;
    await refresh();
    if (warnings?.length) notice = `Ajustes salvos. Aviso: ${warnings.join("; ")}`;
  }

  // A confirmação de descarte não sobrevive à gravação nem fica armada esquecida.
  $effect(() => {
    if (!recording) discarding = false;
  });
  $effect(() => {
    if (!discarding) return;
    const timer = setTimeout(() => (discarding = false), 5000);
    return () => clearTimeout(timer);
  });
  $effect(() => {
    if (!deleting) return;
    const timer = setTimeout(() => (deleting = ""), 5000);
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
        }
      }),
      listen<number[]>("levels", (e) => (levels = e.payload)),
      listen<Ask>("ask", (e) => asks.some((a) => a.id === e.payload.id) || asks.push(e.payload)),
      listen<{ id: number }>("ask-expired", (e) => {
        if (asks[0]?.id === e.payload.id) secret = "";
        asks = asks.filter((a) => a.id !== e.payload.id);
        error = "A pergunta do copiloto expirou sem resposta. Peça de novo no chat.";
      }),
      // Citação clicada no painel flutuante.
      listen<{ path: string; block: number | null }>("open-note", (e) => open(e.payload.path, e.payload.block ?? undefined)),
      listen<{ text: string }>("chat-delta", (e) => {
        const last = chat[chat.length - 1];
        if (busy && last?.role === "assistant") last.text += e.payload.text;
      }),
    ];
    run<Status>("status").then((s) => s && applyStatus(s));
    run<Ask[]>("asks_pending").then((pending) => pending?.forEach((a) => asks.some((x) => x.id === a.id) || asks.push(a)));
    // Primeiro uso: o copiloto conduz a configuração pelo chat.
    run<Config>("config_get").then((c) => {
      if (c && !c.onboarded) send("onboarding");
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

<svelte:window onkeydown={escape} />

<!-- Texto do agente: negrito e citações clicáveis, sem HTML cru. -->
{#snippet rich(text: string)}
  {#each parts(text) as p}
    {#if p.cite}
      {const c = $derived(p.cite)}
      <button class="cite" title="Abrir o trecho de origem" onclick={() => open(c.path, c.block)}>↗ origem</button>
    {:else if p.bold}<strong>{p.bold}</strong>{:else}{p.text}{/if}
  {/each}
{/snippet}

<header>
  {#if recording}
    <span class={["dot", { paused: status.state === "paused" }]}></span>
    <span>{LABEL[status.state]}</span>
    <strong class="timer">{clock(elapsed)}</strong>
    <div class="levels" title="Nível do microfone e do áudio do sistema">
      {#each ["Eu", "Outros"] as who, i}
        <span>{who}</span>
        <meter value={Math.min(1, levels[i] * 8)}></meter>
      {/each}
    </div>
    <button onclick={() => run("record_pause", { paused: status.state !== "paused" })}>{status.state === "paused" ? "Retomar" : "Pausar"}</button>
    <button class="primary" onclick={() => run("record_stop")}>Parar e gerar nota</button>
    {#if discarding}
      <!-- Confirmação em dois cliques, sem depender de diálogo nativo da webview.
           "Manter" ocupa o lugar de "Descartar": um duplo clique não apaga nada. -->
      <button class="keep" onclick={() => (discarding = false)}>Manter</button>
      <button
        class="danger"
        onclick={() => {
          discarding = false;
          run("record_discard");
        }}>Apagar o áudio</button>
    {:else}
      <button class="danger" onclick={() => (discarding = true)}>Descartar</button>
    {/if}
  {:else}
    <button class="record" disabled={working || starting} onclick={record}>{starting ? "Iniciando…" : "● Gravar reunião"}</button>
    <span class={["state", { error: status.state === "error" }]}>{LABEL[status.state] ?? status.state}</span>
  {/if}
  <span class="grow"></span>
  <button
    onclick={async () => {
      config = (await run<Config>("config_get")) ?? null;
      glossary = config?.glossary.join(", ") ?? "";
    }}>Ajustes</button>
</header>

{#if error || notice || status.message}
  <p class={["banner", { error: !!error || (!notice && status.state === "error") }]}>{error || notice || status.message}</p>
{/if}

<main>
  <nav>
    <h2>Reuniões</h2>
    {#each notes as n (n.path)}
      <button class={{ active: current?.path === n.path }} onclick={() => open(n.path)}>
        <small>{day(n.date)} · {n.start}</small>
        {n.title}
      </button>
    {:else}
      <p class="empty">{unreadable ? "Não consegui ler a pasta das notas. Confira o caminho em Ajustes." : "Nenhuma nota ainda. Grave uma reunião para começar."}</p>
    {/each}
    {#if pending.length}
      <h2>Gravações sem nota</h2>
      {#each pending as p (p.name)}
        <div class="pending">
          <small>{day(p.started.slice(0, 10))} · {p.started.slice(11)} · {p.minutes} min</small>
          <button disabled={recording || working} onclick={() => run("session_reprocess", { name: p.name })}>Gerar nota</button>
          {#if deleting === p.name}
            <button class="keep" onclick={() => (deleting = "")}>Manter</button>
            <button class="danger" disabled={working} onclick={() => deleteSession(p.name)}>Apagar o áudio</button>
          {:else}
            <button class="danger" disabled={working} onclick={() => (deleting = p.name)}>Apagar</button>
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
      <label>Importar gravação (caminho do arquivo de áudio ou vídeo)<input bind:value={importing} placeholder="/caminho/reuniao.mp4" /></label>
      <button disabled={!importing.trim() || recording || working || sending}>Importar</button>
    </form>
  </nav>

  <article>
    {#if current}
      {const note = $derived(current.note)}
      {const path = $derived(current.path)}
      <h1>{note.title}</h1>
      <p class="meta">
        {day(note.date)} · {note.start} · {note.duration_min} min
        <button onclick={() => run("note_open", { path, obsidian: true })}>Abrir no Obsidian</button>
        <button onclick={() => run("note_open", { path, obsidian: false })}>Abrir arquivo</button>
        {#if replacing}
          Substitui o resumo e os itens. Seções que você escreveu à mão no arquivo são removidas; uma cópia fica guardada.
          <button onclick={() => (replacing = false)}>Cancelar</button>
          <button class="danger" disabled={working || !!reextracting} onclick={() => reextract(path)}>Substituir</button>
        {:else}
          <button disabled={working || !!reextracting} onclick={() => (replacing = true)}>{reextracting === path ? "Extraindo…" : "Extrair de novo"}</button>
        {/if}
      </p>
      {#if note.summary}
        <h2>Resumo</h2>
        <p>{note.summary}</p>
      {/if}
      {#each SECTIONS as [kind, title]}
        {const items = $derived(note.items.filter((i) => i.kind === kind))}
        {#if items.length}
          <h2>{title}</h2>
          <ul>
            {#each items as item}
              <li class={{ done: item.done }}>
                {item.text}
                {#if item.owner}<span class="tag">@{item.owner}</span>{/if}
                {#if item.due}<span class="tag due">📅 {day(item.due)}</span>{/if}
                {#each item.sources as s}
                  <button class="cite" title="Ver a fala de origem" onclick={() => open(path, s)}>{clock(note.lines.find((l) => l.id === s)?.secs ?? 0)}</button>
                {/each}
              </li>
            {/each}
          </ul>
        {/if}
      {/each}
      {#if note.actions?.length}
        <h2>Ações do copiloto</h2>
        {#each note.actions as a}
          <p class="line agent"><time>{clock(a.secs)}</time> <strong>{a.kind}</strong> {@render rich(a.text)}</p>
        {/each}
      {/if}
      {#if note.screens?.length}
        <h2>Tela</h2>
        {#each note.screens as s}
          <p class="line"><time>{clock(s.secs)}</time> {s.text}</p>
        {/each}
      {/if}
      <h2>Transcrição</h2>
      {#each note.lines as line (line.id)}
        <p class={["line", { hit: highlight === line.id }]} id="s{line.id}">
          <time>{clock(line.secs)}</time> <strong class={{ me: line.speaker === "Eu" }}>{line.speaker}</strong>
          {line.text}
        </p>
      {/each}
    {:else}
      <p class="empty">Escolha uma reunião à esquerda, ou pergunte algo ao copiloto à direita.</p>
    {/if}
  </article>

  <aside>
    <h2>Copiloto <button class="mini" disabled={busy} onclick={() => send("briefing")}>Briefing de hoje</button></h2>
    <div class="messages" bind:this={messages}>
      {#each chat as m}
        <div class="msg {m.role}">
          {@render rich(m.text)}
          {#if !m.text && busy}<em>consultando as notas…</em>{/if}
          {#if m.meta}<small>{m.meta}</small>{/if}
        </div>
      {:else}
        <p class="empty">Pergunte, por exemplo: “o que preciso entregar esta semana?” ou “o que ficou decidido sobre o deploy?”</p>
      {/each}
    </div>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        send();
      }}
    >
      <input bind:value={draft} disabled={asks.length > 0} placeholder="Pergunte ou peça uma configuração" aria-label="Pergunta ao copiloto" />
      {#if busy}<button type="button" onclick={() => run("chat_interrupt")}>Parar</button>{/if}
      <button class="primary" disabled={busy || !draft.trim()}>Enviar</button>
    </form>
  </aside>
</main>

{#if config}
  <div class="overlay">
    <form
      class="settings"
      onsubmit={(e) => {
        e.preventDefault();
        saveConfig();
      }}
    >
      <h2>Ajustes</h2>
      <label>Pasta das notas (pode ficar dentro do seu vault do Obsidian)<input bind:value={config.notes_dir} /></label>
      <label>Glossário, separado por vírgula (nomes, projetos e siglas que a transcrição erra)<input bind:value={glossary} /></label>
      <label>Modelo para extração e chat<input bind:value={config.model_quality} /></label>
      <label>Modelo para ações ao vivo<input bind:value={config.model_live} /></label>
      <label>Modelo de transcrição<input bind:value={config.stt_model} /></label>
      <label>Apagar o áudio bruto depois de (dias)<input type="number" min="0" bind:value={config.audio_retention_days} /></label>
      <label class="check"><input type="checkbox" bind:checked={config.live_transcription} /> Transcrever durante a reunião (necessário para “Sugerir resposta” e “Explicar tela”)</label>
      <label class="check"><input type="checkbox" bind:checked={config.panel_hidden_from_share} /> Esconder o painel do compartilhamento de tela (Windows)</label>
      <label class="check"><input type="checkbox" bind:checked={config.screen_context} disabled={!config.live_transcription} /> Usar a tela como contexto: durante a gravação, captura a tela a cada intervalo e guarda só uma descrição em texto do que mudou{config.live_transcription ? "" : " (precisa da transcrição durante a reunião)"}</label>
      <label>Intervalo entre capturas de tela (segundos)<input type="number" min="5" bind:value={config.screen_interval_secs} /></label>
      <label>Atalho: gravar e parar<input bind:value={config.hotkey_record} /></label>
      <label>Atalho: Sugerir resposta<input bind:value={config.hotkey_suggest} /></label>
      <label>Atalho: Explicar tela<input bind:value={config.hotkey_explain} /></label>
      {#if error}<p class="error">{error}</p>{/if}
      <p>
        <button type="button" onclick={() => (config = null)}>Cancelar</button>
        <button class="primary">Salvar</button>
      </p>
    </form>
  </div>
{/if}

<!-- Depois dos Ajustes no documento: a pergunta fica por cima quando os dois estão abertos. -->
{#if asks.length}
  {const ask = $derived(asks[0])}
  <div class="overlay">
    <!-- A chave recria o formulário a cada pergunta, para o foco valer também na seguinte. -->
    {#key ask.id}
      <form
        class="settings"
        onsubmit={(e) => {
          e.preventDefault();
          answer(ask.kind === "secret" ? secret : true);
        }}
      >
        <h2>{ask.title}</h2>
        {#each ask.lines as line}<p class="change">{line}</p>{/each}
        {#if ask.kind === "secret"}
          <label>Este valor não aparece na conversa nem é enviado ao modelo<input type="password" autocomplete="off" bind:value={secret} {@attach focus} /></label>
        {/if}
        {#if error}<p class="error">{error}</p>{/if}
        <p>
          {#if ask.kind === "secret"}
            <button type="button" onclick={() => answer(false)}>Cancelar</button>
          {:else}
            <button type="button" onclick={() => answer(false)} {@attach focus}>Cancelar</button>
          {/if}
          {#if ask.allow_always}<button type="button" onclick={() => answer("always")}>Sempre permitir esta ferramenta</button>{/if}
          <button class="primary" disabled={ask.kind === "secret" && !secret}>{ask.kind === "secret" ? "Guardar" : "Confirmar"}</button>
        </p>
      </form>
    {/key}
  </div>
{/if}
