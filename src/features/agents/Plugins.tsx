import { useState } from "react";
import { useStoreHandle, useStoreValue } from "@usespice/react";
import { FolderPlus, Download, Search, ShieldCheck, X, Plus, Network } from "lucide-react";
import { agentStore } from "@/features/agents/store";
import type { Plugin, PluginComponent } from "@/edges/agents";
import "@/app/plugins.css";

export interface PluginActions {
  useComponent: (plugin: Plugin, component: PluginComponent) => void;
  setupPlugin: (plugin: Plugin) => void;
}
const pstack = "https://github.com/cursor/plugins/tree/main/pstack";
const sections = ["Skills & Commands", "Agents & Roles", "Rules"] as const;
function group(c: PluginComponent) {
  return c.kind === "agent" ? sections[1] : c.kind === "rule" ? sections[2] : sections[0];
}
export function Plugins({
  initialSource,
  root,
  disabled,
  useComponent,
  setupPlugin,
}: PluginActions & { initialSource?: string; root: string; disabled: boolean }) {
  const actions = useStoreHandle(agentStore);
  const { plugins = [] } = useStoreValue(actions.value);
  const failure = useStoreValue(actions.failure);
  const [query, search] = useState("");
  const [drawer, open] = useState<"github" | "folder" | undefined>(
    initialSource !== undefined ? "github" : undefined,
  );
  const [source, change] = useState(
    !initialSource || initialSource === "pstack" ? pstack : initialSource,
  );
  const [project, setProject] = useState(false);
  const [busy, setBusy] = useState(false);
  const [selected, select] = useState("");
  const [section, setSection] = useState<(typeof sections)[number]>(sections[0]);
  const [confirm, remove] = useState("");
  const [preview, view] = useState<{ id: string; path: string; text: string }>();
  const q = query.trim().toLowerCase();
  const matches = (c: PluginComponent) =>
    (c.name + " " + c.description + " " + c.path).toLowerCase().includes(q);
  const visible = plugins.filter(
    (p) =>
      (!p.root || p.root === root) &&
      (p.name.toLowerCase().includes(q) || p.components.some(matches)),
  );
  const current = visible.find((p) => p.id === selected) ?? visible[0];
  const items =
    current?.components.filter((c) => !q || current.name.toLowerCase().includes(q) || matches(c)) ??
    [];
  const active =
    q && !items.some((c) => group(c) === section) && items[0] ? group(items[0]) : section;
  function pick(id: string) {
    select(id);
    setSection(sections[0]);
    remove("");
    view(undefined);
  }
  function show(kind: "github" | "folder") {
    actions.failure.set("");
    change(kind === "github" ? pstack : "");
    open(kind);
  }
  async function install() {
    setBusy(true);
    try {
      const id = await actions.installPlugin(source.trim(), project ? root : "");
      if (id) {
        await actions.refresh();
        search("");
        pick(id);
        open(undefined);
      }
    } finally {
      setBusy(false);
    }
  }
  async function inspect(plugin: Plugin, path: string) {
    if (preview?.id === plugin.id && preview.path === path) {
      view(undefined);
      return;
    }
    const text = await actions.previewPlugin(plugin.id, path);
    if (text !== undefined) view({ id: plugin.id, path, text });
  }
  return (
    <section className="plugins" aria-label="Plugins">
      <div className="action-bar">
        <label className="action-search">
          <Search size={14} />
          <input
            type="search"
            value={query}
            aria-label="Filter plugins and skills"
            placeholder="Filter plugins and skills…"
            onChange={(e) => search(e.target.value)}
          />
          <span className="kbd-hint">⌘F</span>
        </label>
        <div className="action-buttons">
          <button
            className="control-btn"
            disabled={busy}
            onClick={async () => {
              const path = await actions.folder();
              if (path) {
                show("folder");
                change(path);
              }
            }}
          >
            <FolderPlus size={14} /> Add folder
          </button>
          <button className="btn-primary" disabled={busy} onClick={() => show("github")}>
            <Download size={14} />
            Install from GitHub
          </button>
        </div>
      </div>
      {drawer && (
        <form
          className="inline-drawer open"
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.preventDefault();
              if (!busy) open(undefined);
            }
          }}
          onSubmit={(e) => {
            e.preventDefault();
            if (!busy) void install();
          }}
        >
          <div className="drawer-header">
            <div className="drawer-title">Add Plugin</div>
            <button
              type="button"
              aria-label="Close installation"
              className="icon-btn"
              disabled={busy}
              onClick={() => open(undefined)}
            >
              <X size={14} />
            </button>
          </div>
          <div className="drawer-desc">
            {drawer === "github"
              ? "Enter a public GitHub repository or plugin folder URL. Tex contacts GitHub only when you install."
              : "Select the folder that contains the plugin manifest."}
          </div>
          <div className="drawer-inputs">
            <input
              autoFocus
              className="text-input"
              aria-label={drawer === "github" ? "GitHub URL" : "Plugin folder"}
              value={source}
              type={drawer === "github" ? "url" : "text"}
              required
              disabled={busy}
              readOnly={drawer === "folder"}
              onChange={(e) => change(e.target.value)}
            />
          </div>
          <div className="drawer-footer">
            <select
              className="control-select"
              aria-label="Plugin scope"
              value={project ? "project" : "user"}
              disabled={busy}
              onChange={(e) => setProject(e.target.value === "project")}
            >
              <option value="user">Add for Myself</option>
              <option value="project" disabled={!root}>
                Add to Project
              </option>
            </select>
            <button
              className="btn-primary small"
              disabled={busy || !source.trim() || (project && !root)}
            >
              {busy ? "Installing…" : "Install"}
            </button>
          </div>
        </form>
      )}
      {failure && <div role="alert">{failure}</div>}
      {!current && !drawer && (
        <div className="empty-state">
          {q ? "No matching plugins." : "Add a plugin from a local folder or GitHub."}
          {!q && (
            <button className="btn-primary small" onClick={() => show("github")}>
              Install poteto’s pstack
            </button>
          )}
        </div>
      )}
      {visible.length > 0 && (
        <div className="plugins-strip">
          {visible.map((p) => (
            <button
              key={p.id}
              className={"plugin-selector-card" + (current === p ? " selected" : "")}
              aria-pressed={current === p}
              onClick={() => pick(p.id)}
            >
              <span className="plugin-selector-top">
                <span className="plugin-selector-name">
                  {p.name} <span className="plugin-selector-ver">{p.version}</span>
                </span>
                <span className={"mono-pill" + (p.enabled ? " local" : "")}>
                  {p.enabled ? "On" : "Off"}
                </span>
              </span>
              <span className="plugin-selector-meta">
                {(["skill", "command", "agent", "rule"] as const)
                  .flatMap((kind) => {
                    const count = p.components.filter((c) => c.kind === kind).length;
                    return count
                      ? [
                          count +
                            " " +
                            (kind === "agent" ? "role" : kind) +
                            (count === 1 ? "" : "s"),
                        ]
                      : [];
                  })
                  .join(" · ")}
              </span>
              <span className="plugin-selector-path" title={p.source}>
                {p.source}
              </span>
            </button>
          ))}
        </div>
      )}
      {current && (
        <section className="inspector-card" aria-label={current.name}>
          <div className="inspector-header">
            <div className="inspector-top-row">
              <div className="inspector-title-group">
                <div className="inspector-name-line">
                  <span className="inspector-name">{current.name}</span>
                  {current.version && <span className="mono-pill">{current.version}</span>}
                  <span className="mono-pill local">{current.root ? "Project" : "This Mac"}</span>
                </div>
                <div className="inspector-desc">{current.description}</div>
              </div>
              <div className="inspector-controls">
                <button
                  className="toggle"
                  role="switch"
                  aria-checked={current.enabled}
                  aria-label={"Enable " + current.name}
                  onClick={() => actions.updatePlugin(current.id, { enabled: !current.enabled })}
                />
                <button className="control-btn small danger" onClick={() => remove(current.id)}>
                  Remove
                </button>
              </div>
            </div>
            <div className="inspector-meta-row">
              <span className="inspector-meta-item">{current.source}</span>
              {current.revision && (
                <span className="mono-pill" title={current.revision}>
                  {current.revision.slice(0, 9)}
                </span>
              )}
            </div>
            {current.unsupported.length > 0 && (
              <div className="drawer-desc">
                Unavailable in Tex · {current.unsupported.join(", ")}
              </div>
            )}
            {confirm === current.id && (
              <div className="drawer-footer">
                <span>Remove this copy and its saved roles from Tex?</span>
                <button className="control-btn small" onClick={() => remove("")}>
                  Cancel
                </button>
                <button
                  className="control-btn small danger"
                  onClick={async () => {
                    await actions.removePlugin(current.id);
                    pick("");
                  }}
                >
                  Remove plugin
                </button>
              </div>
            )}
          </div>
          <div className="inspector-subtabs">
            {sections.map((s) => (
              <button
                key={s}
                className={"subtab-btn" + (s === active ? " active" : "")}
                aria-pressed={s === active}
                onClick={() => {
                  setSection(s);
                  search("");
                }}
              >
                {s}
                <span className="tab-pill-count">{items.filter((c) => group(c) === s).length}</span>
              </button>
            ))}
          </div>
          <div className="inspector-list">
            {items
              .filter((c) => group(c) === active)
              .map((c) => {
                const agent = c.kind === "agent";
                const setup = current.name === "pstack" && c.name === "setup-pstack";
                const action = agent ? "Use in Subagents" : setup ? "Configure" : "Add to Chat";
                const shown = preview?.id === current.id && preview.path === c.path;
                return (
                  <div key={c.path} className="inspector-row">
                    <div className="inspector-row-info">
                      <button
                        className="inspector-row-title"
                        aria-expanded={shown}
                        title={"Preview " + c.path}
                        onClick={() => inspect(current, c.path)}
                      >
                        <span className="cmd-code">
                          {agent || c.kind === "rule" ? "" : "/"}
                          {c.name}
                        </span>
                        <span className="tag-muted">{c.kind}</span>
                        {c.readOnly && <span className="tag-muted">Read only</span>}
                      </button>
                      <div className="inspector-row-desc">
                        {setup
                          ? "Choose reusable pstack roles and models in Tex. Cursor settings stay unchanged."
                          : c.description || c.path}
                      </div>
                      {shown && <pre>{preview.text}</pre>}
                    </div>
                    <div className="inspector-row-actions">
                      <button
                        disabled={disabled || !current.enabled}
                        className="control-btn small"
                        aria-label={action + " " + c.name}
                        onClick={() => (setup ? setupPlugin(current) : useComponent(current, c))}
                      >
                        {agent ? <Network size={13} /> : <Plus size={13} />}
                        {action}
                      </button>
                    </div>
                  </div>
                );
              })}
            {!items.some((c) => group(c) === active) && (
              <div className="empty-state">No {active.toLowerCase()} in this plugin.</div>
            )}
          </div>
        </section>
      )}
      <div className="privacy-footer">
        <span className="privacy-footer-left">
          <ShieldCheck size={14} />
          Encrypted on this Mac. Select a document to preview it. Plugins never start scripts, hooks
          or servers on install.
        </span>
      </div>
    </section>
  );
}
