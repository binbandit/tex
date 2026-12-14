import { lazy, Suspense, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useStoreHandle, useStoreValue } from "@usespice/react";
import {
  ArrowUp,
  Archive,
  FolderOpen,
  Keyboard,
  Pencil,
  Settings,
  Trash2,
  ChevronDown,
  Ellipsis,
  Folder,
  Laptop,
  Network,
  PanelLeft,
  Plus,
  ShieldCheck,
  Square,
  X,
} from "lucide-react";
import type {
  Agent,
  Gateway,
  Prompt,
  Task,
  Plugin,
  PluginComponent,
  Subagent,
} from "@/edges/agents";
import { agentStore } from "@/features/agents/store";
import {
  WorkspacePanel,
  WorkspaceRail,
  WorkspaceToggle,
  useRailSpace,
  type ToolTab,
} from "@/features/agents/WorkspacePanel";
import { FindBar } from "@/features/agents/FindBar";
import { RecentChats } from "@/features/agents/RecentChats";
import { modelName } from "@/features/agents/modelName";
import { Timeline } from "@/features/agents/Timeline";
import {
  commandKeys,
  paletteFor,
  shortcut,
  type Command,
  type SearchTab,
} from "@/features/agents/shortcuts";
import { Sidebar, useChatList, basename, type Panel } from "@/features/agents/Sidebar";
import { inboxItems } from "@/features/agents/inboxItems";
import { Dialogs } from "@/features/agents/Dialogs";
import {
  PromptSuggestions,
  promptTrigger,
  type SuggestionKeys,
} from "@/features/agents/PromptSuggestions";
import { menuEvents, focusMenu } from "@/features/agents/menu";
import { ModelPicker, type Choice } from "@/features/agents/ModelPicker";

const Customize = lazy(async () => ({
  default: (await import("@/features/agents/Customize")).Customize,
}));
const PullRequests = lazy(() => import("@/features/agents/PullRequests"));
const Subagents = lazy(() => import("@/features/agents/Subagents"));
const Inbox = lazy(() => import("@/features/agents/Inbox"));
type Menu = "actions" | "agents" | "permissions" | "projects" | "branch" | "/" | "@";
type Draft = Pick<Prompt, "text" | "files" | "team" | "plugins">;
type Place = { id: string; root: string };
const empty = { id: "", root: "" };
const permissions = { ask: "Ask before running", edits: "Auto-approve edits", read: "Read only" };
const modes = [
  { key: "agents", title: "Agent", hint: "Work with your chosen permissions" },
  { key: "chat", title: "Chat", hint: "Explore in read-only mode" },
  { key: "build", title: "Build", hint: "Implement and run project checks" },
] as const;

function fitComposer(node: HTMLTextAreaElement) {
  node.style.height = "auto";
  node.style.height = node.scrollHeight + "px";
}

export function App({ previewNotice }: { previewNotice?: string }) {
  const actions = useStoreHandle(agentStore);
  const {
    tasks,
    reviewCounts,
    detail,
    id,
    branch,
    agents,
    gateways,
    plugins = [],
    preferences = {},
  } = useStoreValue(actions.value);
  const failure = useStoreValue(actions.failure);
  const task = tasks.find((t) => t.id === id);
  const [folder, setFolder] = useState("");
  const [projectBranch, setProjectBranch] = useState<string | null>(null);
  const [projects, setProjects] = useState<string[]>([]);
  const [history, setHistory] = useState({ items: [empty], index: 0 });
  const [preferred, setPreferred] = useState<Choice>();
  const [override, setOverride] = useState<string>();
  const [defaults, setDefaults] = useState<Partial<Record<Agent, string>>>({});
  const [permission, permit] = useState<Prompt["permission"]>("ask");
  const [mode, setMode] = useState<Prompt["mode"]>("agents");
  const [drafts, setDrafts] = useState<Record<string, Draft>>({});
  const [pending, setPending] = useState(false);
  const [menu, setMenu] = useState<Menu | null>(null);
  const [teamOpen, setTeamOpen] = useState(false);
  const [pluginSetup, setup] = useState<Plugin>();
  const [pluginSource, showPlugins] = useState<string>();
  const [roleDraft, editRoles] = useState<Subagent[]>();
  const [panel, setPanel] = useState<Panel | null>(null);
  const [renaming, setRenaming] = useState<Task>();
  const [editing, setEditing] = useState<Gateway | null>(null);
  const [find, setFind] = useState<"chat" | "changes">();
  const [tool, setTool] = useState<ToolTab | null>(null);
  const lastTool = useRef<ToolTab>("Changes");
  const [hiddenRails, setHiddenRails] = useState<Record<string, boolean>>({});
  const hasRailSpace = useRailSpace();
  const showRail = !!task && !tool && hasRailSpace && !hiddenRails[id];
  const [recent, switchRecent] = useState<{ items: Task[]; initial: number }>();
  const [searchTab, setSearchTab] = useState<SearchTab>("All");
  const [page, setPage] = useState<"chat" | "customize" | "inbox" | "pulls">("chat");
  const overlay = page !== "chat";
  const sections = useMemo(() => inboxItems(tasks, reviewCounts ?? {}), [tasks, reviewCounts]);
  const [sidebar, setSidebar] = useState(true);
  const input = useRef<HTMLTextAreaElement>(null);
  const busy = task?.status === "running" || task?.status === "approval";
  const changes = detail?.changes ?? [];
  const root = task?.root ?? folder;
  const roots = [...new Set([...tasks.map((t) => t.root), ...projects])];
  const list = useChatList(tasks, roots);
  const draftKey = id || root;
  const draft = drafts[draftKey] ?? { text: "", files: [] };
  const first = agents.find((a) => a.path)?.agent ?? "codex";
  const choice: Choice = task
    ? { agent: task.agent, model: override ?? task.model, gateway: task.gateway ?? "" }
    : (preferred ?? { agent: first, model: defaults[first] ?? "", gateway: "" });
  const direct = choice.agent === "gateway";
  const gateway = gateways.find((g) => g.id === choice.gateway);
  const connected = !!gateway && gateway.models.includes(choice.model);
  const available = plugins.filter((p) => p.enabled && (!p.root || p.root === root));
  const commands = available.flatMap((plugin) =>
    plugin.components
      .filter((c) => c.kind === "command" || c.kind === "skill")
      .map((component) => ({ plugin, component })),
  );
  const attachedPlugins = draft.plugins ?? [];
  const readOnly = attachedPlugins.some((s) =>
    available.find((p) => p.id === s.id)?.components.some((c) => s.path === c.path && c.readOnly),
  );
  const access = mode === "chat" || readOnly ? "read" : permission;
  const head = id ? branch : projectBranch;
  const setDraft = (part: Partial<Draft>, key = draftKey) =>
    setDrafts((prev) => ({ ...prev, [key]: { ...draft, ...part } }));

  function toggle(next: Menu) {
    setMenu(menu === next ? null : next);
  }
  function show(p: Panel, target?: Task, category: SearchTab = "All") {
    if (p === "Search") setSearchTab(category);
    actions.failure.set("");
    setMenu(null);
    setRenaming(target);
    setPanel(p);
  }
  function blockedInPreview() {
    if (!previewNotice) return false;
    setMenu(null);
    actions.failure.set(previewNotice);
    return true;
  }
  function openGateway(g: Gateway | null) {
    if (blockedInPreview()) return;
    setPage("chat");
    setEditing(g);
    show("Gateway");
  }
  function record(place: Place) {
    setHistory((prev) => {
      const last = prev.items[prev.index];
      if (last?.id === place.id && last.root === place.root) return prev;
      const items = [...prev.items.slice(0, prev.index + 1), place].slice(-100);
      return { items, index: items.length - 1 };
    });
  }
  function navigate(place: Place, index?: number) {
    setFind(undefined);
    const next = tasks.find((t) => t.id === place.id);
    setPage("chat");
    if (index === undefined) record(place);
    else setHistory((prev) => ({ ...prev, index }));
    list.showArchived(!!next?.archived);
    actions.select(next?.id ?? "");
    setFolder(place.root);
    if (next || id) {
      setMode(next?.mode ?? "agents");
      permit(next?.permission ?? "ask");
    }
    setOverride(undefined);
    setMenu(null);
    setPanel(null);
    if (next ? hiddenRails[next.id] : tool === "Chat info") setTool(null);
    requestAnimationFrame(() => input.current?.focus());
  }
  function go(direction: number) {
    const index = history.index + direction;
    const place = history.items[index];
    return place ? () => navigate(place, index) : undefined;
  }
  function start(path = root, preserve = false) {
    navigate({ id: "", root: path });
    if (!preserve) setTool(null);
  }
  function open(t: Task) {
    navigate({ id: t.id, root: t.root });
  }
  async function choose() {
    setMenu(null);
    const path = await actions.folder();
    if (path) {
      setProjects((prev) => [path, ...prev.filter((p) => p !== path)]);
      if (!draftKey && (draft.text || draft.team?.length || draft.plugins?.length)) {
        setDrafts((prev) => {
          const migrated = { ...prev, [path]: draft };
          delete migrated[""];
          return migrated;
        });
      }
      start(path, true);
    }
    return path;
  }
  const suggestions = useRef<SuggestionKeys>(null);
  const trigger = menu === "@" || menu === "/" ? promptTrigger(draft.text) : undefined;
  const promptText = trigger?.prefix ?? draft.text;
  function pluginManager() {
    setDraft({ text: promptText });
    showPlugins("");
    setPage("customize");
    setMenu(null);
  }
  function pluginRole(p: Plugin, c: PluginComponent): Subagent {
    const saved = p.team.find((r) => r.plugin?.path === c.path);
    return (
      saved ?? {
        ...choice,
        plugin: { id: p.id, path: c.path },
        name: c.name,
        instructions: "",
        permission: "read",
      }
    );
  }
  function setupPlugin(plugin: Plugin) {
    actions.failure.set("");
    setMenu(null);
    setup(plugin);
    editRoles(
      plugin.team.length
        ? plugin.team
        : plugin.components
            .filter((c) => c.kind === "agent")
            .slice(0, 4)
            .map((c) => pluginRole(plugin, c)),
    );
    setTeamOpen(true);
  }
  function useComponent(p: Plugin, c: PluginComponent, text = promptText) {
    if (task?.archived || pending) return;
    actions.failure.set("");
    setMenu(null);
    if (p.name === "pstack" && c.name === "setup-pstack") {
      setDraft({ text });
      setupPlugin(p);
      return;
    }
    if (c.kind === "agent") {
      const roles = draft.team ?? [];
      if (roles.length >= 4) {
        actions.failure.set("Use up to four roles per turn.");
        return;
      }
      editRoles([...roles, pluginRole(p, c)]);
      setTeamOpen(true);
      return;
    }
    const next = withComponent(p, c, text);
    if (next) {
      setDraft(next);
      focusComposer();
    }
  }
  function withComponent(p: Plugin, c: PluginComponent, text: string): Draft | undefined {
    const refs = attachedPlugins.filter((s) => s.id !== p.id || s.path !== c.path);
    if (refs.length >= 6) {
      actions.failure.set("Choose up to six plugin components.");
      return;
    }
    return {
      ...draft,
      text,
      plugins: [...refs, { id: p.id, path: c.path }],
      team: draft.team ?? (p.team.length ? p.team : undefined),
    };
  }
  function unpin(index: number) {
    const item = attachedPlugins[index];
    const plugins = attachedPlugins.filter((_, i) => i !== index);
    const team = draft.team?.filter(
      (r) => !r.plugin || r.plugin.id !== item?.id || plugins.some((s) => s.id === r.plugin?.id),
    );
    setDraft({
      plugins: plugins.length ? plugins : undefined,
      team: team?.length ? team : undefined,
    });
  }
  function plan() {
    setMenu(null);
    setMode("chat");
    const prefix = "Plan how to ";
    setDraft({ text: promptText.startsWith(prefix) ? promptText : prefix + promptText });
    input.current?.focus();
  }
  async function attach(skill = false) {
    setPanel(null);
    setMenu(null);
    const path = root || (await choose());
    if (!path) return;
    const files = await actions.files(path);
    if (!files?.length) return;
    if (skill && (files.length !== 1 || basename(files[0] ?? "") !== "SKILL.md")) {
      actions.failure.set("Choose a single SKILL.md in your project.");
      return;
    }
    addFiles(files, skill, id || path);
  }
  function addFiles(files: string[], skill: boolean, key = draftKey) {
    setPage("chat");
    const merged = [...new Set([...draft.files, ...files])];
    if (merged.length > 6) {
      actions.failure.set("Attach at most six files.");
      return;
    }
    const text = skill ? "Follow the attached SKILL.md. " + promptText : promptText;
    setDraft({ text, files: merged }, key);
    input.current?.focus();
  }
  function attachProjectFile(relativePath: string, skill = false) {
    if (!root || task?.archived || pending) return;
    setMenu(null);
    addFiles([root + "/" + relativePath], skill);
  }
  function openTool(next: ToolTab | null) {
    setPage("chat");
    setMenu(null);
    setFind(undefined);
    if (next) lastTool.current = next;
    setTool(next);
  }
  function hideWorkspace() {
    if (task) setHiddenRails((hidden) => ({ ...hidden, [id]: true }));
    openTool(null);
    input.current?.focus();
  }
  function toggleWorkspace() {
    if (!overlay && (tool || showRail)) return hideWorkspace();
    if (task && hasRailSpace) {
      setHiddenRails((hidden) => ({ ...hidden, [id]: false }));
      openTool(null);
    } else {
      openTool(!task && lastTool.current === "Chat info" ? "Changes" : lastTool.current);
    }
  }
  function pick(agent: Agent, g?: Gateway, model = defaults[agent] ?? "") {
    if (task) return;
    setPreferred({ agent, model, gateway: g?.id ?? "" });
    input.current?.focus();
    setMenu(null);
  }
  async function submit() {
    if ((!draft.text.trim() && !attachedPlugins.length) || pending || busy) return;
    let outgoing = draft;
    let turnPermission = access;
    const slash = /^\s*\/([^\s]+)(?:\s+|$)/.exec(draft.text);
    if (slash) {
      const args = draft.text.slice(slash[0].length);
      if (slash[1] === "add-plugin") {
        setDraft({ text: "" });
        showPlugins(args.trim());
        setPage("customize");
        setMenu(null);
        return;
      }
      const matches = commands.filter(
        ({ plugin, component }) =>
          slash[1] === component.name || slash[1] === plugin.name + ":" + component.name,
      );
      const hit = matches[0];
      if (!hit && slash[1]?.includes(":")) {
        actions.failure.set(
          "This plugin command is unavailable. Check the name and project in Customize.",
        );
        return;
      }
      if (matches.length > 1) {
        actions.failure.set("Choose a plugin using /plugin:skill.");
        return;
      }
      if (hit) {
        const { plugin, component } = hit;
        if (!args || (plugin.name === "pstack" && component.name === "setup-pstack")) {
          useComponent(plugin, component, args);
          return;
        }
        const next = withComponent(plugin, component, args);
        if (!next) return;
        outgoing = next;
        if (component.readOnly) turnPermission = "read";
      }
    }
    if (blockedInPreview()) return;
    setMenu(null);
    if (direct ? !connected : !agents.some((a) => a.agent === choice.agent && a.path)) {
      show("Settings");
      return;
    }
    setPending(true);
    try {
      const path = root || (await choose());
      if (!path) return;
      const sent = await actions.send({
        ...outgoing,
        text: outgoing.text.trim() ? outgoing.text : "Run the selected plugin workflow.",
        id,
        root: path,
        ...choice,
        mode,
        permission: turnPermission,
      });
      if (sent) {
        setDrafts((prev) => {
          const next = { ...prev };
          delete next[draftKey];
          delete next[id || path];
          return next;
        });
        if (!id && actions.value.get().id === sent) record({ id: sent, root: path });
      }
    } finally {
      setPending(false);
    }
  }
  async function archive(t: Task) {
    setMenu(null);
    if (
      (await actions.update(t.id, t.title, !t.archived)) !== undefined &&
      actions.value.get().id === t.id &&
      !t.archived
    )
      start();
  }
  useEffect(() => {
    let active = true;
    setProjectBranch(null);
    if (!id && root)
      void actions.branch(root).then((value) => {
        if (active) setProjectBranch(value ?? null);
      });
    return () => {
      active = false;
    };
  }, [actions, id, root]);
  useLayoutEffect(() => {
    const node = input.current;
    if (node) fitComposer(node);
    if (!overlay && node && document.activeElement === document.body) node.focus();
  }, [draft.text, draft.files.length, id, overlay, task?.archived]);
  useEffect(() => {
    const node = input.current;
    if (!node) return;
    let width = node.clientWidth;
    const observer = new ResizeObserver(() => {
      if (width === node.clientWidth) return;
      width = node.clientWidth;
      fitComposer(node);
    });
    observer.observe(node);
    return () => observer.disconnect();
  }, [overlay, task?.archived]);
  const canArchive = !overlay && !!task && !task.archived && !busy;
  function focusComposer() {
    setPage("chat");
    setMenu(null);
    requestAnimationFrame(() => input.current?.focus());
  }
  function run(command: Command) {
    setPanel(null);
    setMenu(null);
    switch (command) {
      case "Pull Requests":
        return setPage(page === "pulls" ? "chat" : "pulls");
      case "Inbox":
        return setPage(page === "inbox" ? "chat" : "inbox");
      case "Go Back":
        return overlay ? setPage("chat") : go(-1)?.();
      case "Go Forward":
        return go(1)?.();
      case "New Agent":
        return start();
      case "Open Folder":
        void choose();
        return;
      case "Toggle Sidebar":
        return setSidebar((v) => !v);
      case "Toggle Apps Panel":
        return toggleWorkspace();
      case "Review Changes":
        return openTool("Changes");
      case "Browse Files":
        return openTool("Files");
      case "New Tab":
        if (!tool || overlay) openTool("Changes");
        requestAnimationFrame(() => document.getElementById("panel-options")?.showPopover());
        return;
      case "Focus Chat Input":
        return focusComposer();
      case "Select Model":
        if (!busy && !task?.archived) {
          setPage("chat");
          setMenu(menu === "agents" ? null : "agents");
        }
        return;
      case "Archive":
        if (canArchive) void archive(task);
        return;
      default:
        show(command);
    }
  }
  function moveChat(step: number) {
    const rows = list.visible;
    const i = rows.findIndex((t) => t.id === id);
    const at = i < 0 ? (step > 0 ? 0 : rows.length - 1) : i + step;
    const target = rows[at];
    if (target) open(target);
    else if (rows.length) start();
  }

  useEffect(() => {
    const dismiss = (e: PointerEvent) => {
      if (!(e.target instanceof Element && e.target.closest(".menu"))) setMenu(null);
    };
    function onKey(e: KeyboardEvent) {
      if (
        teamOpen ||
        e.defaultPrevented ||
        e.isComposing ||
        document.querySelector(".review-popover")
      )
        return;
      const key = shortcut(e);
      if (recent) return;
      if (e.key === "Tab" && e.ctrlKey && (!panel || panel === "Search")) {
        e.preventDefault();
        const items = tasks.filter((t) => t.archived === list.archived).slice(0, 10);
        if (!items.length) return;
        const at = items.findIndex((t) => t.id === id);
        const step = e.shiftKey ? -1 : 1;
        const initial =
          at === -1
            ? e.shiftKey
              ? items.length - 1
              : 0
            : (at + step + items.length) % items.length;
        setPanel(null);
        setMenu(null);
        switchRecent({ items, initial });
        return;
      }
      if (panel) return;
      if (key === "Escape") {
        if (document.querySelector(":popover-open")) return;
        if (menu) {
          setMenu(null);
          input.current?.focus();
        } else if (overlay) setPage("chat");
        else if (find) {
          setFind(undefined);
          focusComposer();
        } else if (tool || showRail) hideWorkspace();
        return;
      }
      if (!e.metaKey && !e.ctrlKey && !e.altKey) return;
      const category = paletteFor(key);
      const command = commandKeys.get(key);
      if (category) show("Search", undefined, category);
      else if (command) {
        if (!e.repeat) run(command);
      } else if (key === "⌥ ⌘ N") start(root, true);
      else if (key === "⌘ L") focusComposer();
      else if (key === "⌘ .") {
        setPage("chat");
        if (root) toggle("projects");
        else void choose();
      } else if (key === "⌥ ⌘ ." && head) {
        setPage("chat");
        toggle("branch");
      } else if (key === "⌘ W" && (overlay || tool || showRail)) {
        if (overlay) setPage("chat");
        else hideWorkspace();
      } else if (!overlay && (key === "⌃ C" || key === "⇧ ⌘ Backspace") && busy) {
        if (!e.repeat) void actions.interrupt(id);
      } else if (key === "⌥ ↓" || key === "⌥ ⌘ ↓") moveChat(1);
      else if (key === "⌥ ↑" || key === "⌥ ⌘ ↑") moveChat(-1);
      else if (/^⌘ [1-9]$/.test(key)) {
        const target = list.visible[Number(key.at(-1)) - 1];
        if (target) open(target);
      } else if (key === "⌘ F") {
        if (page === "pulls") {
          e.preventDefault();
          const search = document.querySelector<HTMLInputElement>(
            ".pulls .search-input, .pulls input.repo-input",
          );
          search?.focus();
          search?.select();
          return;
        }
        const inPanel = e.target instanceof Element && e.target.closest(".workspace-panel");
        const inChat =
          !!id &&
          !overlay &&
          (!tool || (!inPanel && !document.querySelector(".workspace-panel.expanded")));
        if (inChat || (!overlay && tool === "Changes")) {
          const scope = inChat ? "chat" : "changes";
          setFind(scope);
          setMenu(null);
          if (find === scope) {
            const input = document.querySelector<HTMLInputElement>(".find-bar input");
            input?.focus();
            input?.select();
          }
        } else {
          const field = document.querySelector<HTMLInputElement>(
            page === "customize"
              ? ".custom-search input, .plugins .action-search input"
              : ".file-search input",
          );
          field?.focus();
          field?.select();
        }
      } else return;
      e.preventDefault();
    }
    window.addEventListener("keydown", onKey);
    document.addEventListener("pointerdown", dismiss);
    return () => {
      window.removeEventListener("keydown", onKey);
      document.removeEventListener("pointerdown", dismiss);
    };
  });

  const context = (
    <div className="context-bar">
      <div className="menu">
        <button
          type="button"
          className="context-dropdown"
          onClick={() => (root ? toggle("projects") : void choose())}
          title={root || "Choose a project"}
        >
          {!root && <Folder size={14} />}
          <span className="thread-title">{basename(root) || "Open project"}</span>
          <ChevronDown size={12} />
        </button>
        {menu === "projects" && (
          <div className="model-menu open left" tabIndex={-1} ref={focusMenu} {...menuEvents}>
            {id && <div className="usage">Choose a project for a new chat</div>}
            {roots.map((path) => (
              <button type="button" className="model-option" key={path} onClick={() => start(path)}>
                {path}
              </button>
            ))}
            <button type="button" className="model-option" onClick={choose}>
              Open project…
            </button>
          </div>
        )}
      </div>
      {head && (
        <div className="menu">
          <button type="button" className="context-dropdown" onClick={() => toggle("branch")}>
            <span className="thread-title">{head}</span>
            <ChevronDown size={12} />
          </button>
          {menu === "branch" && (
            <div className="model-menu open left" tabIndex={-1} ref={focusMenu} {...menuEvents}>
              <div className="usage">
                Current branch · {head}
                <br />
                {root}
              </div>
              <button
                type="button"
                className="model-option"
                onClick={() => {
                  setMenu(null);
                  if (id) void actions.refresh();
                  else void actions.branch(root).then((b) => setProjectBranch(b ?? null));
                }}
              >
                Refresh branch
              </button>
            </div>
          )}
        </div>
      )}
      <div className="menu permissions-menu">
        <button
          type="button"
          className="context-dropdown"
          aria-label="Permissions"
          title={permissions[access]}
          onClick={() => toggle("permissions")}
        >
          <Laptop size={14} />
          This Mac
          {access !== "ask" && <span> · {access === "read" ? "Read only" : "Auto edits"}</span>}
          <ChevronDown size={12} />
        </button>
        {menu === "permissions" && (
          <div className="model-menu open left" tabIndex={-1} ref={focusMenu} {...menuEvents}>
            {(["ask", "edits", "read"] as const).map((p) => (
              <button
                type="button"
                key={p}
                disabled={mode === "chat" || readOnly}
                className={"model-option" + (access === p ? " selected" : "")}
                onClick={() => {
                  permit(p);
                  focusComposer();
                }}
              >
                {permissions[p]}
              </button>
            ))}
            <div className="usage">
              {mode === "chat"
                ? "Chat uses read-only mode. "
                : readOnly
                  ? "An attached plugin requires read-only mode. "
                  : ""}
              {direct
                ? "Reads and unsandboxed shell commands need approval. The gateway receives tool output."
                : "Your coding CLI enforces its own rules and may send project context to its provider."}
            </div>
          </div>
        )}
      </div>
      <button
        type="button"
        className="subagents-trigger"
        aria-label="Subagents"
        title="Subagents for this turn"
        aria-haspopup="dialog"
        disabled={pending}
        onClick={() => setTeamOpen(true)}
      >
        <Network size={14} /> Subagents
        {!!draft.team?.length && <span className="subagents-count-badge">{draft.team.length}</span>}
      </button>
    </div>
  );
  const modeButtons = (
    <div className="mode-chips" aria-label="Workspace mode">
      {!id && (
        <button type="button" className="mode-chip" onClick={plan} title="Plan in read-only chat">
          Plan New Idea
        </button>
      )}
      {modes.map(({ key, title, hint }) => (
        <button
          key={key}
          type="button"
          disabled={busy}
          title={hint}
          onClick={() => {
            setMode(key);
            focusComposer();
          }}
          aria-pressed={mode === key}
          className={"mode-chip" + (mode === key ? " active" : "")}
        >
          {title}
          {mode === key && !id && <span aria-hidden> ⇧Tab</span>}
        </button>
      ))}
    </div>
  );
  return (
    <div
      className="app-shell"
      data-contrast={preferences.highContrast}
      data-wide={preferences.wideChat}
      data-compact={preferences.compactSidebar}
      data-wrap={preferences.wrapCode}
    >
      {sidebar && (
        <Sidebar
          id={id}
          list={list}
          panel={show}
          page={page}
          attention={sections.attention.length + sections.failed.length}
          setPage={(next) => {
            showPlugins(undefined);
            setPage(next);
            setMenu(null);
          }}
          choose={choose}
          open={open}
          archive={archive}
          rename={(t) => show("Rename task", t)}
          start={start}
          back={overlay ? () => setPage("chat") : go(-1)}
          forward={go(1)}
          collapse={() => setSidebar(false)}
        />
      )}
      {page === "inbox" && (
        <Suspense fallback={<main className="main-canvas" aria-busy />}>
          <Inbox
            sections={sections}
            open={(item, review) => {
              open(item);
              openTool(review ? "Changes" : null);
            }}
            shortcuts={() => show("Keyboard shortcuts")}
            close={focusComposer}
            restoreSidebar={sidebar ? undefined : () => setSidebar(true)}
          />
        </Suspense>
      )}
      {page === "pulls" && (
        <Suspense fallback={<main className="main-canvas" aria-busy />}>
          <PullRequests
            root={root}
            roots={roots}
            tasks={tasks}
            disabled={!!task?.archived || pending}
            close={focusComposer}
            restoreSidebar={sidebar ? undefined : () => setSidebar(true)}
            add={(url) => {
              if (!draft.text.split(/\s+/).includes(url))
                setDraft({
                  text: draft.text + (draft.text && !/\s$/.test(draft.text) ? " " : "") + url,
                });
              focusComposer();
            }}
          />
        </Suspense>
      )}
      {page === "customize" && (
        <Suspense fallback={<main className="main-canvas" aria-busy />}>
          <Customize
            useComponent={(p, c) => useComponent(p, c, draft.text)}
            setupPlugin={setupPlugin}
            pluginSource={pluginSource}
            show={show}
            root={root}
            choose={async () => {
              if (await choose()) setPage("customize");
            }}
            attached={draft.files}
            disabled={!!task?.archived || pending}
            attach={attachProjectFile}
            close={() => setPage("chat")}
            addGateway={() => openGateway(null)}
          />
        </Suspense>
      )}
      <main className="main-canvas" hidden={overlay}>
        <header className="canvas-topbar" data-tauri-drag-region>
          {!sidebar && (
            <button
              className="icon-btn restore-sidebar"
              title="Show sidebar"
              onClick={() => setSidebar(true)}
            >
              <PanelLeft size={16} />
            </button>
          )}
          {task && (
            <button
              className="task-title"
              title={task.title}
              disabled={busy}
              onClick={() => show("Rename task")}
            >
              <span className="thread-title">{task.title}</span>
              <Laptop size={14} />
            </button>
          )}
          <div className="drag" data-tauri-drag-region />
          <div className="menu">
            <button className="icon-btn" aria-label="Window menu" onClick={() => toggle("actions")}>
              <Ellipsis size={16} />
            </button>
            {menu === "actions" && (
              <div
                className="model-menu open down action-menu"
                tabIndex={-1}
                ref={focusMenu}
                {...menuEvents}
              >
                {task && (
                  <>
                    <button
                      className="model-option"
                      disabled={busy}
                      onClick={() => show("Rename task")}
                    >
                      <Pencil size={15} />
                      Rename task
                    </button>
                    <button className="model-option" disabled={busy} onClick={() => archive(task)}>
                      <Archive size={15} />
                      {task.archived ? "Restore" : "Archive"} task
                    </button>
                    <button
                      className="model-option"
                      disabled={busy}
                      onClick={() => show("Delete task")}
                    >
                      <Trash2 size={15} />
                      Delete task…
                    </button>
                    <div className="usage">
                      {task.inputTokens.toLocaleString()} input ·{" "}
                      {task.outputTokens.toLocaleString()} output tokens
                    </div>
                  </>
                )}
                <button className="model-option" onClick={choose}>
                  <FolderOpen size={15} />
                  Open project…
                </button>
                <button className="model-option" onClick={() => show("Keyboard shortcuts")}>
                  <Keyboard size={15} />
                  Keyboard shortcuts
                </button>
                <button className="model-option" onClick={() => show("Settings")}>
                  <Settings size={15} />
                  Settings
                </button>
              </div>
            )}
          </div>
          {!tool && <WorkspaceToggle expanded={showRail} toggle={toggleWorkspace} />}
        </header>
        <div className="chat-workspace">
          <div className={"canvas-center" + (id ? " has-messages" : "")}>
            {find === "chat" && id && !overlay && (
              <FindBar
                scope="chat"
                close={() => {
                  setFind(undefined);
                  focusComposer();
                }}
              />
            )}
            {id && (
              <Timeline
                key={id}
                detail={detail}
                respond={(key, allow) => actions.respond(id, key, allow)}
              />
            )}
            <div className="composer-stack">
              {preferences.showUsage && task && (
                <div className="usage-summary">
                  {task.inputTokens.toLocaleString()} input · {task.outputTokens.toLocaleString()}{" "}
                  output tokens
                </div>
              )}
              {failure && (
                <div className="error" role="alert">
                  {failure}
                  <button
                    className="icon-btn"
                    onClick={() => actions.failure.set("")}
                    aria-label="Dismiss"
                  >
                    <X size={14} />
                  </button>
                </div>
              )}
              {!id && context}
              {direct && (
                <div className="destination">
                  <ShieldCheck size={13} />
                  {connected
                    ? "Sending to " +
                      gateway.url +
                      " · " +
                      modelName(choice.model, gateway) +
                      ". Includes this chat and approved tool results."
                    : "Connection unavailable. Choose a configured model in a new chat."}
                </div>
              )}
              {task?.archived ? (
                <button className="mode-chip" onClick={() => archive(task)}>
                  Restore task to continue
                </button>
              ) : (
                <form
                  className={
                    "composer-box" +
                    (id && !draft.text && !draft.files.length && !attachedPlugins.length
                      ? " compact"
                      : "")
                  }
                  onSubmit={(e) => {
                    e.preventDefault();
                    void submit();
                  }}
                >
                  {(draft.files.length > 0 || attachedPlugins.length > 0) && (
                    <div className="attachments">
                      {attachedPlugins.map((s, index) => {
                        const p = available.find((p) => p.id === s.id);
                        const c = p?.components.find((c) => c.path === s.path);
                        return (
                          <button
                            type="button"
                            className="mode-chip"
                            title={s.path}
                            key={s.id + s.path}
                            onClick={() => unpin(index)}
                          >
                            {p && c ? "/" + p.name + ":" + c.name : "Unavailable plugin"}
                            <X size={11} />
                          </button>
                        );
                      })}
                      {draft.files.map((file) => (
                        <button
                          type="button"
                          key={file}
                          className="mode-chip"
                          title={file}
                          onClick={() => setDraft({ files: draft.files.filter((f) => f !== file) })}
                        >
                          {basename(file)}
                          <X size={11} />
                        </button>
                      ))}
                    </div>
                  )}
                  {trigger && (
                    <PromptSuggestions
                      plugins={[
                        { label: "/add-plugin", run: pluginManager },
                        ...commands.map(({ plugin, component }) => ({
                          label: "/" + plugin.name + ":" + component.name,
                          run: () => useComponent(plugin, component),
                        })),
                      ]}
                      ref={suggestions}
                      kind={trigger.kind}
                      query={trigger.query}
                      project={root}
                      choose={() => void attach(trigger.kind === "/")}
                      attach={attachProjectFile}
                      plan={busy ? undefined : plan}
                    />
                  )}
                  <textarea
                    ref={input}
                    className="composer-input"
                    aria-label="Prompt composer"
                    rows={id ? 1 : 2}
                    value={draft.text}
                    disabled={pending}
                    spellCheck={false}
                    autoComplete="off"
                    autoCorrect="off"
                    placeholder={
                      busy
                        ? "Draft a follow-up"
                        : id
                          ? "Send follow-up"
                          : "Plan, Build, / for skills, @ for context"
                    }
                    onChange={(e) => {
                      const { value, selectionStart } = e.target;
                      setDraft({ text: value });
                      setMenu(
                        selectionStart === value.length
                          ? (promptTrigger(value)?.kind ?? null)
                          : null,
                      );
                    }}
                    onClick={() => {
                      if (trigger) setMenu(null);
                    }}
                    onKeyDown={(e) => {
                      if (e.nativeEvent.isComposing) return;
                      if (
                        trigger &&
                        !e.shiftKey &&
                        !e.metaKey &&
                        !e.ctrlKey &&
                        !e.altKey &&
                        suggestions.current?.handle(e.key)
                      ) {
                        e.preventDefault();
                        return;
                      }
                      if (trigger && ["ArrowLeft", "ArrowRight", "Home", "End"].includes(e.key))
                        setMenu(null);
                      if (
                        !busy &&
                        e.shiftKey &&
                        !e.ctrlKey &&
                        !e.metaKey &&
                        !e.altKey &&
                        e.key === "Tab"
                      ) {
                        e.preventDefault();
                        setMenu(null);
                        const next =
                          modes[(modes.findIndex((m) => m.key === mode) + 1) % modes.length];
                        if (next) setMode(next.key);
                      } else if (
                        e.key === "Enter" &&
                        !e.shiftKey &&
                        (!preferences.commandEnter || e.metaKey || e.ctrlKey)
                      ) {
                        e.preventDefault();
                        void submit();
                      }
                    }}
                  />
                  <div className="composer-footer">
                    <button
                      type="button"
                      className="plus-circle-btn"
                      aria-label="Attach context"
                      title="Attach project files"
                      onClick={() => attach()}
                    >
                      <Plus size={16} />
                    </button>
                    <div className="composer-right">
                      <ModelPicker
                        agents={agents}
                        gateways={gateways}
                        choice={choice}
                        busy={busy}
                        locked={!!id}
                        setModel={(model) =>
                          task ? setOverride(model) : setPreferred({ ...choice, model })
                        }
                        pick={pick}
                        add={() => openGateway(null)}
                        open={menu === "agents"}
                        toggle={() => toggle("agents")}
                      />
                      {busy ? (
                        <button
                          key="stop"
                          type="button"
                          className="submit-btn"
                          aria-label="Stop agent"
                          onClick={() => actions.interrupt(id)}
                        >
                          <Square size={11} fill="currentColor" />
                        </button>
                      ) : (
                        <button
                          key="submit"
                          type="submit"
                          className="submit-btn"
                          aria-label="Send prompt"
                          disabled={
                            pending ||
                            (!draft.text.trim() && !attachedPlugins.length) ||
                            (direct && !connected)
                          }
                        >
                          <ArrowUp size={16} />
                        </button>
                      )}
                    </div>
                  </div>
                </form>
              )}
              {id ? (
                <div className="follow-controls">
                  {context}
                  {modeButtons}
                </div>
              ) : (
                modeButtons
              )}
            </div>
          </div>
          {showRail && <WorkspaceRail task={task} changes={changes} open={openTool} />}
        </div>
      </main>
      {!overlay && tool && (
        <WorkspacePanel
          dismissFind={find === "changes" ? () => setFind(undefined) : undefined}
          task={task}
          gateway={gateway}
          branch={head}
          tab={tool}
          open={openTool}
          close={hideWorkspace}
          root={root}
          choose={choose}
          attached={draft.files}
          attach={attachProjectFile}
          disabled={!!task?.archived || pending}
          changes={changes}
          busy={busy}
          review={(path, revert) => actions.review(id, path, revert)}
        />
      )}
      {recent && (
        <RecentChats
          {...recent}
          close={() => switchRecent(undefined)}
          select={(t) => {
            switchRecent(undefined);
            open(t);
          }}
        />
      )}
      {teamOpen && (
        <Suspense fallback={null}>
          <Subagents
            agents={agents}
            gateways={gateways}
            parent={choice}
            plugins={available}
            preset={pluginSetup}
            errorMessage={pluginSetup ? failure : undefined}
            readOnly={!pluginSetup && access === "read"}
            initial={roleDraft ?? draft.team ?? []}
            close={() => {
              setTeamOpen(false);
              setup(undefined);
              editRoles(undefined);
            }}
            apply={async (team) => {
              if (pluginSetup) {
                if ((await actions.updatePlugin(pluginSetup.id, { team })) === undefined) return;
                setup(undefined);
                editRoles(undefined);
                setTeamOpen(false);
                return;
              }
              editRoles(undefined);
              setDraft({ team: team.length ? team : undefined });
              setTeamOpen(false);
              focusComposer();
            }}
          />
        </Suspense>
      )}
      {panel && (
        <Dialogs
          key={panel}
          panel={panel}
          editing={editing}
          task={renaming ?? task}
          defaults={defaults}
          setDefault={(agent, model) => {
            setDefaults((d) => ({ ...d, [agent]: model }));
            if (choice.agent === agent && !id) setPreferred({ ...choice, model });
          }}
          openGateway={openGateway}
          close={() => setPanel(null)}
          attachSkill={() => void attach(true)}
          search={{
            select: open,
            run,
            initial: searchTab,
            canArchive,
            project: task?.archived || pending ? "" : root,
            attachFile: (path) => {
              setPanel(null);
              attachProjectFile(path);
            },
          }}
          deleted={(key) => {
            setDrafts((prev) => {
              const result = { ...prev };
              delete result[key];
              return result;
            });
            start();
          }}
        />
      )}
    </div>
  );
}
