import { expect, test } from "bun:test";
import { modelName, portkeyModelName } from "@/features/agents/modelName";

test("labels region-prefixed Bedrock ids", () => {
  expect(portkeyModelName("@bedrock-au/au.anthropic.claude-opus-5-5")).toBe("AU · Opus 5.5");
  expect(portkeyModelName("@bedrock-us/us.anthropic.claude-sonnet-4-5")).toBe("US · Sonnet 4.5");
  expect(portkeyModelName("global.anthropic.claude-haiku-4-5")).toBe("GLOBAL · Haiku 4.5");
});

test("drops date and version suffixes", () => {
  expect(portkeyModelName("@bedrock/us.anthropic.claude-sonnet-4-5-20250929-v1:0")).toBe(
    "US · Sonnet 4.5",
  );
  expect(portkeyModelName("eu.anthropic.claude-opus-4-1-20250805-v1:0")).toBe("EU · Opus 4.1");
  expect(portkeyModelName("@bedrock/apac.anthropic.claude-sonnet-4-20250514-v1:0")).toBe(
    "APAC · Sonnet 4",
  );
  expect(portkeyModelName("us.anthropic.claude-3-5-sonnet-20241022-v2:0")).toBe("US · Sonnet 3.5");
});

test("labels ids without a region prefix", () => {
  expect(portkeyModelName("@bedrock/anthropic.claude-haiku-4-5-20251001-v1:0")).toBe("Haiku 4.5");
  expect(portkeyModelName("@anthropic/claude-sonnet-4-5")).toBe("Sonnet 4.5");
  expect(portkeyModelName("claude-3-haiku-20240307")).toBe("Haiku 3");
});

test("falls back to the raw id", () => {
  for (const id of [
    "",
    "@azure/team-deployment",
    "@openai/gpt-4o",
    "us.meta.llama3-70b-instruct-v1:0",
    "au.anthropic.claude-instant-v1",
    "claude-opus",
    "claude-opus-5-5-preview",
    "@bedrock/au.claude-opus-5-5",
  ])
    expect(portkeyModelName(id)).toBe(id);
});

test("only relabels Portkey gateway models", () => {
  const id = "au.anthropic.claude-opus-5-5";
  expect(modelName(id, { portkey: true })).toBe("AU · Opus 5.5");
  expect(modelName(id, { portkey: false })).toBe(id);
  expect(modelName(id)).toBe(id);
});
