<!-- Painel flutuante das ações ao vivo: estado da gravação, resposta em streaming, fontes e acompanhamento. -->
<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import Busy from "./Busy.svelte";
  import { parts } from "./text";

  type Spoken = { speaker: string; text: string };

  let kind = $state("");
  let asked = $state("");
  let answer = $state("");
  let error = $state("");
  let busy = $state(false);
  let draft = $state("");
  let heard = $state<Spoken[]>([]);
  let waiting = $state(""); // o que falta para a ação clicada começar
  let recorder = $state("idle");
  let keys = $state({ suggest: "", explain: "" }); // atalhos, para mostrar nos botões

  // O painel é a única coisa à vista durante a reunião: o estado da gravação fica sempre no topo.
  const STATE: Record<string, string> = { recording: "Gravando", paused: "Em pausa" };
  const EMPTY: Record<string, string> = {
    recording: "Ouvindo a reunião. Últimas falas:",
    paused: "Gravação em pausa: nada está sendo ouvido.",
  };
  const session = $derived(recorder in STATE); // as ações ao vivo só existem durante uma gravação
  const source = (path: string) => path.replace(/^.*\//, "").replace(/\.md$/, "");

  // O erro de uma ação chega pelo evento `live-done`; aqui só evita rejeição solta.
  const run = (cmd: string, args?: Record<string, unknown>) => invoke(cmd, args).catch(() => {});

  /// Trava os botões já no clique; a resposta anterior fica na tela até o `live-start`.
  async function act(cmd: string, hint: string) {
    busy = true;
    waiting = hint;
    error = "";
    await run(cmd);
    busy = false;
    waiting = ""; // o `live-done` já fez isto; garante que nada fique preso
  }

  function followup(e: Event) {
    e.preventDefault();
    const text = draft.trim();
    if (!text || busy) return;
    draft = "";
    run("live_followup", { text });
  }

  /// Volta à escuta: some a resposta, ficam as últimas falas.
  function clear() {
    if (!busy) kind = asked = answer = error = "";
  }

  onMount(() => {
    const off = [
      listen<{ kind: string; question?: string }>("live-start", (e) => {
        kind = e.payload.kind;
        asked = e.payload.question ?? "";
        answer = error = "";
        busy = true;
        waiting = "";
      }),
      listen<{ text: string }>("live-delta", (e) => (answer += e.payload.text)),
      listen<{ error: string | null }>("live-done", (e) => {
        busy = false;
        waiting = "";
        error = e.payload.error ?? "";
      }),
      listen<{ state: string }>("status", (e) => (recorder = e.payload.state)),
      // Vem a lista pronta: uma fala nova pode mudar a ordem ou tirar um eco que já estava na tela.
      listen<Spoken[]>("live-heard", (e) => (heard = e.payload)),
    ];
    invoke<{ state: string }>("status").then((s) => (recorder = s.state)).catch(() => {});
    invoke<{ hotkey_suggest: string; hotkey_explain: string }>("config_get").then((c) => (keys = { suggest: c.hotkey_suggest, explain: c.hotkey_explain })).catch(() => {});
    return () => off.forEach((p) => p.then((f) => f()));
  });
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && clear()} />

<div class="panel">
  <header>
    {#if session}<span class={["dot", recorder === "paused" ? "paused" : "live"]} aria-hidden="true"></span>{/if}
    <strong role="status">{STATE[recorder] ?? "Sem gravação"}</strong>
    <span class="grow"></span>
    {#if (answer || error) && !busy}<button onclick={clear}>Limpar</button>{/if}
    <button disabled={busy || !session} title={keys.suggest && `Atalho: ${keys.suggest}`} onclick={() => act("live_suggest", "ouvindo o fim da fala…")}>Sugerir resposta</button>
    <button disabled={busy || !session} title={keys.explain && `Atalho: ${keys.explain}`} onclick={() => act("live_explain", "escolha a área da tela…")}>Explicar tela</button>
  </header>

  <div class="answer">
    <!-- Só a resposta é anunciada, e só quando termina: as falas da reunião ficam fora da região viva. -->
    <div aria-live="polite" aria-busy={busy}>
      {#if waiting}<p><em><Busy /> {waiting}</em></p>{/if}
      {#if kind}<p class="asked">{kind}{asked ? `: ${asked}` : ""}</p>{/if}
      {#if answer}
        {#each parts(answer) as p}{#if p.cite}{const c = $derived(p.cite)}<button class="cite" aria-label="Abrir a origem em {source(c.path)}" title={source(c.path)} onclick={() => run("focus_note", { path: c.path, block: c.block })}>origem</button>{:else if p.bold}<strong>{p.bold}</strong>{:else}{p.text}{/if}{/each}
      {:else if busy && !waiting}
        <em><Busy /> pensando…</em>
      {/if}
      {#if error}<p class="error" role="alert">{error}</p>{/if}
    </div>
    {#if !answer && !busy && !error}
      <p class="empty">{EMPTY[recorder] ?? "Nenhuma gravação em andamento."}</p>
      {#if recorder === "recording"}
        {#each heard as h}
          <p class="heard"><strong class={{ me: h.speaker === "Eu" }}>{h.speaker}</strong> {h.text}</p>
        {/each}
      {/if}
    {/if}
  </div>

  <form onsubmit={followup}>
    <input bind:value={draft} disabled={busy || !answer} placeholder={answer ? "Pergunta de acompanhamento" : "Peça uma sugestão primeiro"} aria-label="Pergunta de acompanhamento" />
  </form>
</div>
