<!-- A logo como indicador de "trabalhando": as barras trocam de altura e o pingo pula de uma para a outra.
     É decorativa: o texto ao lado diz o que está acontecendo. Não pulsa, para não se confundir com o ponto de gravação. -->
<svg viewBox="0 0 256 256" aria-hidden="true">
  <rect class="a" x="48" y="16" width="64" height="224" />
  <rect class="b" x="144" y="16" width="64" height="224" />
  <circle cx="80" cy="48" r="32" />
</svg>

<style>
  svg {
    flex: none;
    width: 1.15em;
    height: 1.15em;
    overflow: visible; /* o pulo do pingo passa do topo */
    vertical-align: -0.2em;
    fill: currentColor;
  }

  rect,
  circle {
    transform-box: fill-box;
    animation: 1.6s ease-in-out infinite;
  }

  rect {
    transform-origin: 50% 100%;
    animation-name: swap;
  }

  /* Parada, é a logo: barra curta à esquerda (128 de 224). */
  .a {
    transform: scaleY(0.571);
  }

  .b {
    animation-delay: -0.8s; /* meia volta: uma sobe enquanto a outra desce */
  }

  circle {
    fill: var(--accent);
    animation-name: hop;
  }

  @keyframes swap {
    0%,
    35%,
    100% {
      transform: scaleY(0.571);
    }
    50%,
    85% {
      transform: scaleY(1);
    }
  }

  @keyframes hop {
    0%,
    35%,
    100% {
      transform: translate(0, 0);
    }
    42.5%,
    92.5% {
      transform: translate(48px, -40px);
    }
    50%,
    85% {
      transform: translate(96px, 0);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    rect,
    circle {
      animation: none;
    }
  }
</style>
