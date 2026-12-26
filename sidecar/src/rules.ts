// Regras puras do sidecar, separadas de main.ts (que lê o stdin ao ser importado) para terem teste.

const READS = /(^|_)(get|list|search|read|describe|fetch|find|show|status|view|count)(_|$)/i;
/// Casados em qualquer posição: um falso positivo só custa uma confirmação a mais.
const WRITES = new RegExp(
  [
    "write|create|update|delete|remove|send|add|post|put|set|reply|forward|trash|share|upload|comment|label|kill|run|compile|merge|approve|draft",
    "execute|exec|insert|replace|edit|patch|mark|move|rename|archive|cancel|close|drop|assign|transition|publish|import|deploy|trigger|invite|schedule|book",
    "accept|decline|start|stop|enable|disable|grant|revoke|reset|clear|purge|apply|submit|sync|copy|link|resolve|reopen|lock|pin|star|mute|subscribe|vote|react",
    "call|invoke|save|store|modify|change|toggle|flag|snooze|dismiss|restore|flush|clean|wipe|truncate|alter|transfer|pay|order|buy",
  ].join("|"),
  "i",
);
/// Duas ações no mesmo nome (`search_and_x`, `get_or_x`): a segunda pode ser escrita.
const COMPOUND = /(^|_)(and|or)(_|$)/i;

/** Ferramenta de conector cujo nome indica só leitura. Na dúvida, devolve false (pede confirmação). */
export function isReadOnlyTool(toolName: string): boolean {
  if (!toolName.startsWith("mcp__")) return false;
  const name = toolName.split("__").slice(2).join("__");
  return READS.test(name) && !WRITES.test(name) && !COMPOUND.test(name);
}

const MAX_CONFIRM_CHARS = 20_000;

/** O que o usuário confere antes de autorizar: a entrada inteira ou, acima do teto, um corte declarado na primeira linha. */
export function confirmDetail(input: unknown): string {
  const detail = JSON.stringify(input, null, 1) ?? "";
  if (detail.length <= MAX_CONFIRM_CHARS) return detail;
  return `ATENÇÃO: a entrada tem ${detail.length} caracteres; abaixo aparecem só os primeiros ${MAX_CONFIRM_CHARS}. Recuse se precisar conferir tudo.\n${detail.slice(0, MAX_CONFIRM_CHARS)}`;
}

/** Motivo pelo qual um nome de conector não serve, ou null. */
export function connectorNameProblem(name: string): string | null {
  if (!name) return "o conector está sem nome";
  if (name === "app" || name === "memoria") return "nome reservado pelo próprio app; use outro";
  if (name.includes("__")) return "o nome não pode ter dois sublinhados seguidos";
  if (!/^[A-Za-z0-9_-]+$/.test(name)) return "o nome só pode ter letras sem acento, números, - e _";
  return null;
}

/** `version` ("2.1.323 (Claude Code)") é mais antiga que `min` ("2.1.326")? Versão ilegível conta como antiga. */
export function olderThan(version: string, min: string): boolean {
  const parse = (v: string) => /^\s*(\d+)\.(\d+)\.(\d+)/.exec(v)?.slice(1).map(Number);
  const a = parse(version);
  const b = parse(min);
  if (!a || !b) return true;
  const i = a.findIndex((n, k) => n !== b[k]);
  return i >= 0 && a[i]! < b[i]!;
}
