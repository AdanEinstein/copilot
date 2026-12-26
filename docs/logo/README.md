# Copilot — guia do logo

## 1. O logo

**Ideia:** o "il" de copilot vira pausa + ponto de REC. Dois lado a lado, um deles gravando.

| Arquivo | Uso |
|---|---|
| `copilot-wordmark.svg` | Assinatura principal |
| `copilot-stacked.svg` | Espaços quadrados (tela de abertura, capa) |
| `copilot-symbol.svg` | Símbolo, a partir de 48 px |
| `copilot-symbol-small.svg` | Símbolo até 32 px (barras mais grossas, na grade de 16) |
| `*-reversed.svg` | Fundo escuro: traço mais fino e vermelho mais claro |
| `copilot-animado.svg` | Abertura animada (site e splash do app) |
| `copilot-app-icon.svg` | Ícone do app e favicon |
| `copilot-tray-rec.svg` | Ícone da bandeja enquanto grava |
| `variantes/` | Uma cor: preto e branco (SVG e PNG) |
| `png/` | Versões coloridas em PNG |
| `web/` | `favicon.ico`, PNGs, manifesto e trecho de `<head>` |
| `apresentacao.html`, `apresentacao/` | Prancha com mockups |
| `conceitos/` | Rodada 1 (três direções) |

Não existe versão "símbolo + wordmark" na horizontal: o "il" apareceria duas vezes.

## 2. Área de respiro

Deixe livre, em volta do logo, **1 × o diâmetro do ponto vermelho**. A medida acompanha o tamanho do logo.

## 3. Tamanho mínimo

| Versão | Tela | Impressão |
|---|---|---|
| Wordmark | 80 px de largura | 20 mm |
| Símbolo | 16 px (use `-small` ou o ícone do app) | 5 mm |

## 4. Cores

| Nome | HEX | RGB | CMYK (aprox.) | Pantone (aprox.) |
|---|---|---|---|---|
| Tinta | `#1f2328` | 31 35 40 | 22 12 0 84 | 426 C |
| Papel | `#f6f5f2` | 246 245 242 | 0 0 2 4 | — |
| Vermelho REC | `#dc2626` | 220 38 38 | 0 83 83 14 | 1795 C |
| Vermelho REC (fundo escuro) | `#ef4444` | 239 68 68 | — | — |

Tinta, Papel e Vermelho REC são as mesmas variáveis da interface (`--text`, `--bg`, `--rec` em `ui/src/app.css`).

CMYK e Pantone são conversões aproximadas, sem prova de impressão.

Contraste do ponto: 4,4:1 sobre Papel e 4,2:1 sobre Tinta (o mínimo para elemento gráfico é 3:1).

**Pares aprovados:** colorido sobre Papel ou branco · invertido sobre Tinta · preto sobre branco · branco sobre Vermelho REC (só no ícone "gravando").

## 5. Tipografia

O wordmark é desenhado com círculos e hastes, sem fonte. Não redigite "copilot" em outra fonte para imitar o logo. A interface segue com a fonte do sistema.

## 6. No app

| Estado | Ícone |
|---|---|
| Janela, barra de tarefas, bandeja parada | `src-tauri/icons/icon.*` (fundo Tinta, ponto vermelho) |
| Bandeja gravando | `src-tauri/icons/rec.png` (fundo vermelho, "il" branco) |

Para regerar os ícones do app a partir do SVG:

```bash
ui/node_modules/.bin/tauri icon docs/logo/copilot-app-icon.svg -o /tmp/icones
```

Copie de `/tmp/icones` só os arquivos que já existem em `src-tauri/icons` (o comando também gera pastas de Android e iOS, que o projeto não usa).

## 7. Movimento

| Onde | O que acontece | Arquivo |
|---|---|---|
| Abertura (splash do app, cabeçalho do site) | As barras do "il" sobem, o pingo acende e pisca, o resto do nome aparece. 1,15 s, uma vez | `copilot-animado.svg` |
| Ação pendente no app | As barras trocam de altura e o pingo pula de uma para a outra, em ciclo de 1,6 s | `ui/src/Busy.svelte` |

- O pingo só **pulsa** quando o app está gravando. O indicador de ação pendente não pulsa.
- Com "reduzir movimento" ligado no sistema, a abertura não aparece no app e as logos ficam paradas.
- `copilot-animado.svg` em `<img>` sai com tinta de papel, para placa escura. Em linha no HTML, a variável `--cpl-ink` troca a tinta.

## 8. Não faça

Não estique · não troque as cores · não gire · não ponha sombra, contorno ou degradê · não separe o ponto das barras · não use o colorido sobre fundo de foto sem uma placa Tinta ou Papel atrás.

## 9. Pendências

- "Copilot" é nome muito usado por outras empresas. Antes de distribuir, faça uma busca de marca profissional.
- O ícone da bandeja ainda não foi visto no Windows (tema claro e escuro).
- Não há PDF nem EPS para gráfica; os SVGs são os originais.
