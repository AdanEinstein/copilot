/// Separa negrito e citações `[[nota#^s31]]` do texto do agente, sem usar HTML cru.
export function parts(text: string) {
  return text.split(/(\[\[[^\]]+\]\]|\*\*[^*\n]+\*\*)/).map((p) => {
    const cite = p.match(/^\[\[([^\]#|]+)(?:#\^s(\d+))?/);
    if (cite) return { cite: { path: `${cite[1]}.md`, block: cite[2] ? Number(cite[2]) : undefined } };
    return p.startsWith("**") && p.endsWith("**") && p.length > 4 ? { bold: p.slice(2, -2) } : { text: p };
  });
}
