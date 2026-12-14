import type { Gateway } from "@/edges/agents";

// "@bedrock-au/au.anthropic.claude-opus-5-5-20260101-v1:0" -> region "au", rest "opus-5-5"
const claudeId =
  /^(?:@[^/]+\/)?(?:(?<region>[a-z]+(?:-[a-z]+)*)\.(?=anthropic\.))?(?:anthropic\.)?claude-(?<rest>.+?)(?:-\d{8})?(?:-v\d+(?::\d+)?)?$/;
const familyFirst = /^(?<family>opus|sonnet|haiku)-(?<major>\d+)(?:-(?<minor>\d{1,2}))?$/;
const versionFirst = /^(?<major>\d+)(?:-(?<minor>\d{1,2}))?-(?<family>opus|sonnet|haiku)$/;

/** Turns a Portkey Claude model id into a short label, or returns the id unchanged. */
export function portkeyModelName(id: string): string {
  const { region, rest = "" } = claudeId.exec(id)?.groups ?? {};
  const { family, major, minor } =
    familyFirst.exec(rest)?.groups ?? versionFirst.exec(rest)?.groups ?? {};
  if (!family || !major) return id;
  const name = `${family[0]?.toUpperCase()}${family.slice(1)} ${minor ? `${major}.${minor}` : major}`;
  return region ? `${region.toUpperCase()} · ${name}` : name;
}

export function modelName(model: string, gateway?: Pick<Gateway, "portkey">): string {
  return gateway?.portkey ? portkeyModelName(model) : model;
}
