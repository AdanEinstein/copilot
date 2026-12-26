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

  // O erro de uma ação chega pelo evento `live-done`; aqui só evita rejeição solta.
  const run = (cmd: string, args?: Record<string, unknown>) => invoke(cmd, args).catch(() => {});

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
      }),
      listen<{ text: string }>("live-delta", (e) => (answer += e.payload.text)),
      listen<{ error: string | null }>("live-done", (e) => {
        busy = false;
        error = e.payload.error ?? "";
      }),
      listen<Spoken>("live-segment", (e) => (heard = [...heard.slice(-2), e.payload])),
    ];
    return () => off.forEach((p) => p.then((f) => f()));
  });
</script>

<div class="panel">
  <header>
    <strong>{kind || "Copiloto ao vivo"}</strong>
    <span class="grow"></span>
    <button disabled={busy} onclick={() => run("live_suggest")}>Sugerir resposta</button>
    <button disabled={busy} onclick={() => run("live_explain")}>Explicar tela</button>
  </header>

  <div class="answer" aria-live="polite">
    {#if asked}<p class="asked">{asked}</p>{/if}
    {#if error}
      <p class="error">{error}</p>
    {:else if answer}
      {#each parts(answer) as p}
        {#if p.cite}
          {const c = $derived(p.cite)}
          <button class="cite" title="Abrir o trecho de origem" onclick={() => run("focus_note", { path: c.path, block: c.block })}>↗ origem</button>
        {:else if p.bold}<strong>{p.bold}</strong>{:else}{p.text}{/if}
      {/each}
    {:else if busy}
      <em>pensando…</em>
    {:else}
      <p class="empty">Ouvindo a reunião. Últimas falas:</p>
      {#each heard as h}
        <p class="heard"><strong>{h.speaker}</strong> {h.text}</p>
      {/each}
    {/if}
  </div>

  <form onsubmit={followup}>
    <input bind:value={draft} disabled={busy || !answer} placeholder="Pergunta de acompanhamento" aria-label="Pergunta de acompanhamento" />
  </form>
</div>
