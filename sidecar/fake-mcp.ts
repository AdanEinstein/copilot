// Servidor MCP de mentira (stdio) para testar conectores: uma ferramenta que só lê
// e uma que escreve. Usado por test.ts; não faz parte do app.
import { createInterface } from "node:readline";

const tools = [
  { name: "list_tickets", description: "Lista os tickets abertos.", inputSchema: { type: "object", properties: {} } },
  { name: "create_ticket", description: "Cria um ticket.", inputSchema: { type: "object", properties: { title: { type: "string" } }, required: ["title"] } },
];
const reply = (id: unknown, result: unknown) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, result }) + "\n");

createInterface({ input: process.stdin }).on("line", (line) => {
  const m = JSON.parse(line);
  if (m.method === "initialize") reply(m.id, { protocolVersion: m.params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: "tickets", version: "1" } });
  else if (m.method === "tools/list") reply(m.id, { tools });
  else if (m.method === "tools/call") {
    const text = m.params.name === "list_tickets" ? "T-1: Revisar o rollback" : `CRIADO: ${m.params.arguments.title}`;
    reply(m.id, { content: [{ type: "text", text }] });
  } else if (m.id !== undefined) reply(m.id, {});
});
