import { setImmediate } from "node:timers/promises";
import { EdgeCallFailure } from "@usespice/rpc";
import { expect, test } from "bun:test";
import type { Client, Snapshot } from "@/edges/agents";
import { createAgents } from "@/features/agents/store";

function fixture() {
  let subscriber: Parameters<Client["subscribe"]>[0] | undefined;
  const snapshots: ReturnType<typeof Promise.withResolvers<Snapshot>>[] = [];
  const client: Client = {
    subscribe: (handlers) => {
      subscriber = handlers;
      return () => {
        subscriber = undefined;
      };
    },
    snapshot: () => {
      const deferred = Promise.withResolvers<Snapshot>();
      snapshots.push(deferred);
      return deferred.promise;
    },
    installPlugin: async () => {
      throw Error("Unexpected plugin install");
    },
    removePlugin: async () => null,
    updatePlugin: async () => null,
    previewPlugin: async () => "",
    submitPullReview: async () => {
      throw Error("Unexpected review submission");
    },
    githubOrigin: async () => null,
    pulls: async () => {
      throw Error("Unexpected network request");
    },
    pullDetail: async () => {
      throw Error("Unexpected network request");
    },
    pullFiles: async () => {
      throw Error("Unexpected network request");
    },
    openPull: async () => {
      throw Error("Unexpected network request");
    },
    branch: async () => null,
    projectFiles: async () => ({ paths: [], truncated: false }),
    setPreference: async () => null,
    acknowledgeFailure: async () => null,
    interrupt: async () => null,
    send: async () => "",
    review: async () => null,
    respond: async () => null,
    update: async () => null,
    delete: async () => null,
    forgetGateway: async () => null,
    configure: async () => null,
    discover: async () => [],
  };
  const store = createAgents("test", { client, files: async () => null, folder: async () => null });
  const answer = (index: number, text: string, inspect?: string, stream = "a") => {
    const snapshot = snapshots[index];
    if (!snapshot) throw new Error("Missing snapshot request");
    snapshot.resolve({
      reviewCounts: {},
      preview: inspect
        ? { id: inspect, branch: null, activity: null, files: [], pending: 0, latest: text }
        : null,
      preferences: {},
      tasks: [],
      agents: [],
      branch: null,
      gateways: [],
      detail: { entries: [], changes: [], live: { text, stream, activity: null } },
    });
  };
  return { store, answer, snapshots, events: () => subscriber };
}

test("an older snapshot cannot replace a newly selected task", async () => {
  const { store, answer } = fixture();
  store.select("first");
  store.select("second");
  answer(1, "latest");
  answer(0, "late");
  await setImmediate();
  expect(store.value.get().id).toBe("second");
  expect(store.value.get().detail?.live?.text).toBe("latest");
});

test("a late inbox preview cannot replace a newer selection or change the open chat", async () => {
  const { store, answer } = fixture();
  store.select("draft");
  store.inspect("a");
  store.inspect("b");
  answer(2, "new", "b");
  answer(1, "old", "a");
  answer(0, "older");
  await setImmediate();
  expect(store.value.get().id).toBe("draft");
  expect(store.value.get().preview?.id).toBe("b");
  store.inspect("");
  expect(store.value.get().preview).toBeNull();
  answer(3, "new");
});

test("only observed tasks subscribe, Unicode chunks survive in-flight refreshes", async () => {
  const { store, events, answer, snapshots } = fixture();
  expect(snapshots).toHaveLength(0);
  const stop = store.value.subscribe(() => {});
  await Promise.resolve();
  store.select("task");
  answer(1, "é");
  await setImmediate();
  const refresh = store.refresh();
  const chunk = { id: "task", stream: "a", text: "!", offset: 2 };
  events()?.delta?.(chunk);
  events()?.delta?.(chunk);
  events()?.delta?.({ ...chunk, id: "unrelated", offset: 3 });
  answer(2, "é");
  await refresh;
  expect(store.value.get().detail?.live?.text).toBe("é!");
  stop();
  await Promise.resolve();
  expect(events()).toBeUndefined();
});

test("an older snapshot cannot undo an acknowledged plugin change", async () => {
  const { store, snapshots } = fixture();
  const plugin = {
    id: "demo",
    name: "demo",
    source: "/local",
    root: "",
    revision: null,
    description: "",
    version: "1",
    enabled: true,
    team: [],
    unsupported: [],
    components: [],
  };
  store.value.update((data) => ({ ...data, plugins: [plugin] }));
  const previous = store.value.get();
  const old = store.refresh();
  await store.updatePlugin(plugin.id, { enabled: false });
  expect(store.value.get().plugins?.[0]?.enabled).toBe(false);
  snapshots[0]?.resolve(previous);
  await old;
  expect(store.value.get().plugins?.[0]?.enabled).toBe(false);
  snapshots[1]?.resolve(store.value.get());
});

test("changes during a read queue one follow-up without starving the current snapshot", async () => {
  const { store, events, answer, snapshots } = fixture();
  const stop = store.value.subscribe(() => {});
  await Promise.resolve();
  const changed = () => events()?.changed?.({ id: "task" });
  changed();
  await Promise.resolve();
  changed();
  await Promise.resolve();
  expect(snapshots).toHaveLength(1);
  answer(0, "partial");
  await setImmediate();
  expect(store.value.get().detail?.live?.text).toBe("partial");
  expect(snapshots).toHaveLength(2);
  answer(1, "complete");
  await setImmediate();
  expect(store.value.get().detail?.live?.text).toBe("complete");
  expect(snapshots).toHaveLength(2);
  stop();
});

test("a failed read reports Spice detail and still services a queued change", async () => {
  const { store, events, answer, snapshots } = fixture();
  const stop = store.value.subscribe(() => {});
  events()?.changed?.({ id: "task" });
  snapshots[0]?.reject(new EdgeCallFailure("app/snapshot", "Project unavailable"));
  await setImmediate();
  expect(store.failure.get()).toBe("Project unavailable");
  expect(snapshots).toHaveLength(2);
  answer(1, "recovered");
  await setImmediate();
  expect(store.value.get().detail?.live?.text).toBe("recovered");
  stop();
});

test("gaps recover from a snapshot and the next stream starts at byte zero", async () => {
  const { store, events, answer, snapshots } = fixture();
  const stop = store.value.subscribe(() => {});
  store.select("task");
  answer(1, "é");
  await setImmediate();
  events()?.delta?.({ id: "task", stream: "a", offset: 8, text: "!" });
  expect(store.value.get().detail?.live?.text).toBe("é");
  expect(snapshots).toHaveLength(3);
  answer(2, "éabcdef!");
  await setImmediate();
  expect(store.value.get().detail?.live?.text).toBe("éabcdef!");
  events()?.delta?.({ id: "task", stream: "b", offset: 0, text: "start" });
  answer(3, "start", undefined, "b");
  await setImmediate();
  events()?.delta?.({ id: "task", stream: "b", offset: 5, text: "!" });
  expect(store.value.get().detail?.live?.text).toBe("start!");
  stop();
});
