<!-- Abertura: a logo se monta sobre a janela e some. Só na janela principal. -->
<script lang="ts">
  import logo from "../../docs/logo/copilot-animado.svg?raw"; // arquivo nosso: o `@html` não recebe texto de fora

  let show = $state(true);
  // A logo se monta em 1,15 s; o véu some em seguida (ver `leave`).
  setTimeout(() => (show = false), 1600);
</script>

{#if show}
  <div class="splash" aria-hidden="true">{@html logo}</div>
{/if}

<style>
  .splash {
    position: fixed;
    inset: 0;
    z-index: 100;
    display: grid;
    place-items: center;
    background: var(--bg);
    --cpl-ink: var(--text);
    animation: leave 0.3s 1.3s ease-in forwards;
  }

  .splash :global(svg) {
    width: min(300px, 50vw);
  }

  @keyframes leave {
    to {
      opacity: 0;
    }
  }

  /* Sem movimento não há abertura: a janela aparece direto. */
  @media (prefers-reduced-motion: reduce) {
    .splash {
      display: none;
    }
  }
</style>
