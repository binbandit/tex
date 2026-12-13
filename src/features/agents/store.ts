import { ClassifiedFailure, createResourceStore, createStore, declareStore } from "@usespice/core";
import { EdgeCallFailure } from "@usespice/rpc";
import type { Client, Prompt, Snapshot, Configuration, Preference } from "@/edges/agents";

export interface Ports {
  client: Client;
  folder: () => Promise<string | null>;
  files: (root: string) => Promise<string[] | null>;
}

declare module "@usespice/core" {
  interface Register {
    ports: Ports;
  }
}

type Session = Snapshot & { id: string };
const empty: Session = {
  id: "",
  preview: null,
  reviewCounts: {},
  preferences: {},
  gateways: [],
  tasks: [],
  detail: null,
  branch: null,
  agents: [],
};
export function createAgents(name: string, { client, folder, files }: Ports) {
  let selected = "";
  let inspecting = "";
  let bytes = 0;
  const encoder = new TextEncoder();
  const failure = createStore("", { name: name + ".failure" });
  function report(error: unknown) {
    failure.set(
      error instanceof EdgeCallFailure
        ? error.detail
        : error instanceof Error
          ? error.message
          : String(error),
    );
  }

  const snapshots = createResourceStore<Snapshot>({
    async read() {
      try {
        return await client.snapshot({ id: selected, inspect: inspecting });
      } catch (error) {
        throw new ClassifiedFailure({ code: "snapshot", error });
      }
    },
  });

  // Navigation supersedes stale reads. Background changes request one more read after the current one.
  function refresh() {
    return snapshots.refresh({ quiet: true });
  }

  snapshots.onSettle((result) => {
    if (result.status === "failed") return report(result.failure.error);
    if (result.status !== "ready") return;
    const data = result.value;
    const live = data.detail?.live;
    const previous = value.get().detail?.live;
    // A channel delta can arrive while an older snapshot is in flight.
    const detail =
      data.detail &&
      live &&
      previous &&
      live.stream === previous.stream &&
      live.text.length < previous.text.length
        ? { ...data.detail, live: { ...live, text: previous.text } }
        : data.detail;
    bytes = encoder.encode(detail?.live?.text).length;
    value.set({ ...data, detail, id: selected }, { commit: "transition" });
  });
  const value = createStore<Session>(empty, {
    name,
    onObserved() {
      const stop = client.subscribe({
        changed: snapshots.invalidate,
        busy: () => failure.set("Stop the running tasks before closing Tex."),
        delta: (chunk) => {
          if (chunk.id !== selected) return;
          const current = value.get();
          const detail = current.detail;
          const live = detail?.live;
          if (!live || !detail || live.stream !== chunk.stream || chunk.offset > bytes) {
            snapshots.invalidate();
            return;
          }
          if (chunk.offset < bytes) return;
          bytes += encoder.encode(chunk.text).length;
          value.set(
            { ...current, detail: { ...detail, live: { ...live, text: live.text + chunk.text } } },
            { commit: "transition" },
          );
        },
      });
      void refresh();
      return () => {
        snapshots.reset();
        stop();
      };
    },
  });
  function select(id: string) {
    selected = id;
    failure.set("");
    value.update((data) => ({ ...data, id, detail: null, branch: null }));
    void refresh();
  }
  async function act<T>(operation: () => Promise<T>) {
    failure.set("");
    try {
      return await operation();
    } catch (error) {
      report(error);
      return undefined;
    }
  }
  return {
    value,
    failure,
    select,
    inspect: (id: string) => {
      if (id === inspecting) return;
      inspecting = id;
      failure.set("");
      value.update((data) => ({ ...data, preview: null }));
      void refresh();
    },
    refresh,
    folder: () => act(folder),
    branch: (root: string) => act(() => client.branch({ root })),
    github: client,
    projectFiles: (root: string) => client.projectFiles({ root }),
    setPreference: (name: Preference, enabled: boolean) =>
      act(() => client.setPreference({ name, enabled })),
    files: (root: string) => act(() => files(root)),
    send: async (prompt: Prompt) => {
      const id = await act(() => client.send(prompt));
      if (id && selected === prompt.id) select(id);
      return id;
    },
    installPlugin: (source: string, root: string) =>
      act(() => client.installPlugin({ source, root })),
    removePlugin: (id: string) => act(() => client.removePlugin({ id })),
    updatePlugin: (
      id: string,
      options: { enabled: boolean } | { team: NonNullable<Prompt["team"]> },
    ) =>
      act(async () => {
        const saved = await client.updatePlugin({ id, ...options });
        // The next keystroke can invoke a skill before its changed event reaches the composer.
        value.update((session) => ({
          ...session,
          plugins: session.plugins?.map((plugin) =>
            plugin.id === id ? { ...plugin, ...options } : plugin,
          ),
        }));
        void refresh();
        return saved;
      }),
    previewPlugin: (id: string, path: string) => act(() => client.previewPlugin({ id, path })),
    configure: (config: Configuration) => act(() => client.configure(config)),
    discover: (config: Configuration) => act(() => client.discover(config)),
    forgetGateway: (id: string) => act(() => client.forgetGateway({ id })),
    delete: (id: string) => act(() => client.delete({ id })),
    acknowledgeFailure: (id: string, updated: number) =>
      act(() => client.acknowledgeFailure({ id, updated })),
    interrupt: (id: string) => act(() => client.interrupt({ id })),
    respond: (id: string, approval: string, allow: boolean) =>
      act(() => client.respond({ id, approval, allow })),
    update: (id: string, title: string, archived: boolean) =>
      act(() => client.update({ id, title, archived })),
    review: (id: string, path: string, revert: boolean) =>
      act(() => client.review({ id, path, revert })),
  };
}
export const agentStore = declareStore({
  name: "agents",
  dependencies: [],
  create: ({ name, ports }) => createAgents(name, ports),
});
