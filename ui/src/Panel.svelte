<!-- Painel flutuante das ações ao vivo: resposta em streaming, fontes e acompanhamento. -->
<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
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

  const EMPTY: Record<string, string> = {
    recording: "Ouvindo a reunião. Últimas falas:",
    paused: "Gravação em pausa: nada está sendo ouvido.",
  };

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
      listen<Spoken>("live-segment", (e) => (heard = [...heard.slice(-2), e.payload])),
    ];
    invoke<{ state: string }>("status").then((s) => (recorder = s.state)).catch(() => {});
    return () => off.forEach((p) => p.then((f) => f()));
  });
</script>

<div class="panel">
  <header>
    <strong>{kind || "Copiloto ao vivo"}</strong>
    <span class="grow"></span>
    <button disabled={busy} onclick={() => act("live_suggest", "ouvindo o fim da fala…")}>Sugerir resposta</button>
    <button disabled={busy} onclick={() => act("live_explain", "escolha a área da tela…")}>Explicar tela</button>
  </header>

  <div class="answer" aria-live="polite">
    {#if waiting}<p><em>{waiting}</em></p>{/if}
    {#if asked}<p class="asked">{asked}</p>{/if}
    {#if answer}
      {#each parts(answer) as p}
        {#if p.cite}
          {const c = $derived(p.cite)}
          <button class="cite" title="Abrir o trecho de origem" onclick={() => run("focus_note", { path: c.path, block: c.block })}>↗ origem</button>
        {:else if p.bold}<strong>{p.bold}</strong>{:else}{p.text}{/if}
      {/each}
    {:else if busy && !waiting}
      <em>pensando…</em>
    {:else if !busy && !error}
      <p class="empty">{EMPTY[recorder] ?? "Nenhuma gravação em andamento."}</p>
      {#if recorder === "recording"}
        {#each heard as h}
          <p class="heard"><strong>{h.speaker}</strong> {h.text}</p>
        {/each}
      {/if}
    {/if}
    {#if error}<p class="error">{error}</p>{/if}
  </div>

  <form onsubmit={followup}>
    <input bind:value={draft} disabled={busy || !answer} placeholder="Pergunta de acompanhamento" aria-label="Pergunta de acompanhamento" />
  </form>
</div>
