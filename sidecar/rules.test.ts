// Testes das regras puras (sem login do Claude). Uso: bun test rules.test.ts
import { expect, test } from "bun:test";
import { confirmDetail, connectorNameProblem, isReadOnlyTool, olderThan } from "./src/rules";

test.each(["mcp__tickets__list_tickets", "mcp__ado__core_list_projects", "mcp__ado__repo_search_commits", "mcp__x__get_item", "mcp__x__describe_table"])("leitura passa direto: %s", (name) => {
  expect(isReadOnlyTool(name)).toBe(true);
});

test.each([
  "mcp__x__find_and_replace",
  "mcp__x__execute_query",
  "mcp__x__mark_as_read",
  "mcp__x__get_or_insert",
  "mcp__x__search_and_archive",
  "mcp__x__query",
  "mcp__ado__wit_query",
  "mcp__tickets__create_ticket",
  "mcp__x__move_to_list",
  "mcp__x__change_status",
  "Bash",
  "mcp__x__do_thing",
])("pede confirmação: %s", (name) => {
  expect(isReadOnlyTool(name)).toBe(false);
});

test("detalhe da confirmação: entrada curta sai inteira", () => {
  const input = { title: "Atualizar runbook", body: "x".repeat(5000) };
  expect(confirmDetail(input)).toBe(JSON.stringify(input, null, 1));
});

test("detalhe da confirmação: entrada longa avisa e corta em 20000", () => {
  const input = { body: "x".repeat(30_000) };
  const full = JSON.stringify(input, null, 1);
  const detail = confirmDetail(input);
  const lineEnd = detail.indexOf("\n");
  expect(detail.slice(0, lineEnd)).toBe(`ATENÇÃO: a entrada tem ${full.length} caracteres; abaixo aparecem só os primeiros 20000. Recuse se precisar conferir tudo.`);
  expect(detail.slice(lineEnd + 1)).toBe(full.slice(0, 20_000));
});

test("nome de conector", () => {
  for (const ok of ["ado", "meu-servidor_2"]) expect(connectorNameProblem(ok)).toBeNull();
  for (const bad of ["app", "memoria", "a__b", "", "com espaço"]) expect(connectorNameProblem(bad)).toBeString();
});

test("versão do CLI", () => {
  expect(olderThan("2.1.323 (Claude Code)", "2.1.326")).toBe(true);
  for (const ok of ["2.1.326", "2.2.0", "3.0.0"]) expect(olderThan(ok, "2.1.326")).toBe(false);
  expect(olderThan("lixo", "2.1.326")).toBe(true);
});
