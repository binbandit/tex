import { pullMethods } from "@/edges/pulls";
import {
  declareRpcEdge,
  rpcString,
  rpcBoolean,
  rpcNumber,
  rpcArray,
  rpcOptional,
  rpcObject,
  rpcUnion,
  rpcLiteral,
  rpcType,
  rpcMethod,
  rpcNullableMethod,
  type EdgeClient,
  type ArgsOf,
} from "@usespice/rpc";

const id = { id: rpcString() };
const agent = rpcUnion(
  rpcLiteral("codex"),
  rpcLiteral("claude"),
  rpcLiteral("gemini"),
  rpcLiteral("antigravity"),
  rpcLiteral("gateway"),
);
const selection = rpcObject({ id: rpcString(), path: rpcString() });
const team = rpcOptional(
  rpcArray(
    rpcObject({
      name: rpcString(),
      plugin: rpcOptional(selection),
      agent,
      model: rpcString(),
      gateway: rpcString(),
      permission: rpcUnion(rpcLiteral("read"), rpcLiteral("ask")),
      instructions: rpcString(),
    }),
  ),
);
const prompt = rpcMethod<string>().args({
  ...id,
  gateway: rpcString(),
  root: rpcString(),
  text: rpcString(),
  files: rpcArray(rpcString()),
  model: rpcString(),
  agent,
  team,
  plugins: rpcOptional(rpcArray(selection)),
  mode: rpcUnion(rpcLiteral("agents"), rpcLiteral("chat"), rpcLiteral("build")),
  permission: rpcUnion(rpcLiteral("ask"), rpcLiteral("edits"), rpcLiteral("read")),
});
export type Prompt = ArgsOf<typeof prompt>;
export type Subagent = NonNullable<Prompt["team"]>[number];
export interface PluginComponent {
  kind: "skill" | "command" | "agent" | "rule";
  name: string;
  description: string;
  path: string;
  readOnly: boolean;
}
export interface Plugin {
  id: string;
  name: string;
  version: string;
  description: string;
  source: string;
  root: string;
  enabled: boolean;
  revision: string | null;
  components: PluginComponent[];
  unsupported: string[];
  team: Subagent[];
}
export type Agent = Prompt["agent"];
export type Task = Omit<Prompt, "text" | "files" | "gateway" | "team" | "plugins"> & {
  gateway: string | null;
  status: "running" | "approval" | "complete" | "failed" | "stopped";
  archived: boolean;
  failureSeen: boolean;
  title: string;
  updated: number;
  inputTokens: number;
  outputTokens: number;
};
export type Entry = { time: number } & (
  | { kind: "user"; text: string; files: string[] }
  | { kind: "assistant" | "notice"; text: string }
  | { kind: "tool"; name: string; args: unknown; output: string; failed: boolean }
);
export interface Change {
  path: string;
  added: number;
  removed: number;
  patch: string;
}
export interface Live {
  stream: string;
  text: string;
  worker?: string | null;
  activity: {
    handoff?: boolean;
    worker?: string | null;
    approval: string;
    name: string;
    args: unknown;
  } | null;
}
export interface Gateway {
  id: string;
  url: string;
  portkey: boolean;
  models: string[];
}
export type Configuration = Gateway & { key: string };
const config = {
  ...id,
  key: rpcString(),
  url: rpcString(),
  portkey: rpcBoolean(),
  models: rpcArray(rpcString()),
};
const setPreference = rpcNullableMethod<never>().args({
  name: rpcUnion(
    rpcLiteral("wideChat"),
    rpcLiteral("compactSidebar"),
    rpcLiteral("wrapCode"),
    rpcLiteral("commandEnter"),
    rpcLiteral("showUsage"),
    rpcLiteral("highContrast"),
  ),
  enabled: rpcBoolean(),
});
export type Preference = ArgsOf<typeof setPreference>["name"];
export type ProjectFiles = { paths: string[]; truncated: boolean };
export interface InboxPreview {
  id: string;
  branch: string | null;
  activity: Live["activity"];
  pending: number;
  files: Omit<Change, "patch">[];
  latest: string | null;
}
export interface Snapshot {
  plugins?: Plugin[];
  reviewCounts: Record<string, number>;
  preview: InboxPreview | null;
  preferences: Partial<Record<Preference, boolean>>;
  gateways: Gateway[];
  tasks: Task[];
  detail: { entries: Entry[]; changes: Change[]; live: Live | null } | null;
  branch: string | null;
  agents: { agent: Agent; path: string | null }[];
}

export const agents = declareRpcEdge("agents", {
  methods: {
    ...pullMethods,
    installPlugin: rpcMethod<string>().args({ source: rpcString(), root: rpcString() }),
    removePlugin: rpcNullableMethod<never>().args(id),
    updatePlugin: rpcNullableMethod<never>().args({
      ...id,
      team,
      enabled: rpcOptional(rpcBoolean()),
    }),
    previewPlugin: rpcMethod<string>().args({ ...id, path: rpcString() }),
    setPreference,
    projectFiles: rpcMethod<ProjectFiles>().args({ root: rpcString() }),
    branch: rpcNullableMethod<string>().args({ root: rpcString() }),
    configure: rpcNullableMethod<never>().args(config),
    discover: rpcMethod<string[]>().args(config),
    forgetGateway: rpcNullableMethod<never>().args(id),
    delete: rpcNullableMethod<never>().args(id),
    snapshot: rpcMethod<Snapshot>().args({ ...id, inspect: rpcString() }),
    send: prompt,
    respond: rpcNullableMethod<never>().args({ ...id, approval: rpcString(), allow: rpcBoolean() }),
    acknowledgeFailure: rpcNullableMethod<never>().args({ ...id, updated: rpcNumber() }),
    interrupt: rpcNullableMethod<never>().args(id),
    update: rpcNullableMethod<never>().args({ ...id, title: rpcString(), archived: rpcBoolean() }),
    review: rpcNullableMethod<never>().args({ ...id, path: rpcString(), revert: rpcBoolean() }),
  },
  events: rpcType<{
    changed: { id: string };
    delta: { id: string; stream: string; offset: number; text: string };
    busy: Record<string, never>;
  }>(),
});
export type Client = EdgeClient<typeof agents>;
