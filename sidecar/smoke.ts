// A0.2: uma query() com o login do Claude CLI. Uso: bun smoke.ts [modelo]
import { query } from "@anthropic-ai/claude-agent-sdk";

const t0 = performance.now();
const ms = () => Math.round(performance.now() - t0);
let first = 0;

const q = query({
  prompt: "Responda só com a palavra: funcionando",
  options: {
    model: process.argv[2] ?? "claude-haiku-5-5",
    tools: [],
    settingSources: [],
    strictMcpConfig: true,
    persistSession: false,
    includePartialMessages: true,
    systemPrompt: "Você é um teste de fumaça. Responda em uma palavra.",
    // COPILOT_CLAUDE=/caminho/do/claude testa o CLI instalado em vez do binário do SDK.
    pathToClaudeCodeExecutable: process.env.COPILOT_CLAUDE,
  },
});

for await (const m of q) {
  if (m.type === "system" && m.subtype === "init") console.log(`init ${ms()} ms · modelo ${m.model} · auth ${m.apiKeySource}`);
  if (m.type === "stream_event" && m.event.type === "content_block_delta" && m.event.delta.type === "text_delta" && !first) {
    first = ms();
    console.log(`primeiro token ${first} ms`);
  }
  if (m.type === "result") {
    console.log(`fim ${ms()} ms · ${m.subtype} · ${"result" in m ? m.result : ""} · US$ ${m.total_cost_usd}`);
    process.exit(m.subtype === "success" ? 0 : 1);
  }
}
