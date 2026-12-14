import { Plugins, type PluginActions } from "@/features/agents/Plugins";
import { useState } from "react";
import { useStoreHandle, useStoreValue } from "@usespice/react";
import {
  ArrowLeft,
  Box,
  ChevronDown,
  FileText,
  Folder,
  Plus,
  RefreshCw,
  Search,
  Sparkles,
  Terminal,
  type LucideIcon,
} from "lucide-react";
import { agentStore } from "@/features/agents/store";
import { names } from "@/features/agents/ModelPicker";
import { gatewayName } from "@/features/agents/GatewayForm";
import { modelName } from "@/features/agents/modelName";
import { basename, type Panel } from "@/features/agents/Sidebar";
import { useProjectFiles, type FileContext } from "@/features/agents/ProjectFiles";

const tabs = ["Agents", "Models", "Skills", "Rules", "Plugins"] as const;
type Category = (typeof tabs)[number];
interface Resource {
  name: string;
  detail: string;
  icon: LucideIcon;
  action: string;
  run: () => void;
  disabled?: boolean;
}
type Props = FileContext &
  PluginActions & {
    pluginSource?: string;
    show: (panel: Panel) => void;
    close: () => void;
    addGateway: () => void;
  };

export function Customize({
  root,
  attached,
  attach,
  disabled,
  choose,
  show,
  close,
  addGateway,
  useComponent,
  setupPlugin,
  pluginSource,
}: Props) {
  const actions = useStoreHandle(agentStore);
  const { agents, gateways } = useStoreValue(actions.value);
  const failure = useStoreValue(actions.failure);
  const [tab, select] = useState<Category>(pluginSource !== undefined ? "Plugins" : "Agents");
  const [query, search] = useState("");
  const local = tab === "Skills" || tab === "Rules";
  const { paths, loading, error, reload, truncated } = useProjectFiles(local ? root : "");
  const resources: Resource[] = [];
  if (tab === "Agents") {
    for (const agent of agents)
      resources.push({
        name: names[agent.agent],
        detail: agent.path ?? "Not installed",
        icon: Terminal,
        action: agent.path ? "Configure" : "Setup",
        run: () => show(agent.path ? "Models" : "Connect CLI"),
      });
  } else if (tab === "Models") {
    for (const g of gateways)
      for (const model of g.models)
        resources.push({
          name: modelName(model, g),
          detail: gatewayName(g) + " · " + g.url,
          icon: Box,
          action: "Manage",
          run: () => show("Models"),
        });
  } else {
    const skill = tab === "Skills";
    for (const path of paths) {
      const file = basename(path);
      if (!file) continue;
      if (
        skill
          ? file !== "SKILL.md"
          : !/(^|\/)(AGENTS\.md|GEMINI\.md|CLAUDE\.md|\.cursorrules|rules\/.+\.mdc?)$/i.test(path)
      )
        continue;
      const added = attached.includes(root + "/" + path);
      resources.push({
        name: skill ? (path.split("/").at(-2) ?? file) : file,
        detail: path,
        icon: skill ? Sparkles : FileText,
        action: added ? "Attached" : "Attach",
        run: () => attach(path, skill),
        disabled: disabled || added,
      });
    }
  }
  const matches = resources.filter((r) =>
    (r.name + " " + r.detail).toLowerCase().includes(query.toLowerCase().trim()),
  );
  return (
    <main className="main-canvas customize" aria-label="Customize workspace">
      <header className="canvas-topbar" data-tauri-drag-region>
        <div className="drag" data-tauri-drag-region />
        <button className="icon-btn" onClick={close} title="Back to chat">
          <ArrowLeft size={16} />
        </button>
      </header>
      <div className="custom-scroll">
        <div className="custom-content">
          {tab !== "Plugins" && (
            <div className="custom-search">
              <label className="field-search">
                <Search size={14} />
                <input
                  autoComplete="off"
                  type="search"
                  aria-label="Search resources"
                  placeholder={"Search " + tab.toLowerCase() + "..."}
                  value={query}
                  onChange={(e) => search(e.target.value)}
                />
              </label>
              <button className="mode-chip" onClick={() => show("Settings")}>
                Open Settings
              </button>
            </div>
          )}
          <div className="category-tabs">
            <button
              className="mode-chip project-scope"
              title={root || "Choose a project"}
              onClick={choose}
            >
              <Folder size={14} />
              <span className="thread-title">{basename(root) || "Open project"}</span>
              <ChevronDown size={13} />
            </button>
            <span className="separator" />
            {tabs.map((t) => (
              <button
                key={t}
                className={"mode-chip" + (tab === t ? " active" : "")}
                aria-pressed={tab === t}
                onClick={() => {
                  select(t);
                  search("");
                }}
              >
                {t}
              </button>
            ))}
          </div>
          {tab === "Plugins" ? (
            <Plugins
              initialSource={pluginSource}
              root={root}
              disabled={disabled}
              useComponent={useComponent}
              setupPlugin={setupPlugin}
            />
          ) : (
            <>
              {failure && <div role="alert">{failure}</div>}
              <div className="custom-heading">
                <span>
                  {tab === "Agents"
                    ? "Coding agents"
                    : tab === "Models"
                      ? "Gateway models"
                      : "Project " + tab.toLowerCase()}{" "}
                  <span className="muted">{matches.length}</span>
                </span>
                {tab === "Agents" && (
                  <button
                    className="icon-btn"
                    title="Refresh agents"
                    onClick={() => actions.refresh()}
                  >
                    <RefreshCw size={14} />
                  </button>
                )}
                {tab === "Models" && (
                  <button className="setting-button" onClick={addGateway}>
                    <Plus size={14} />
                    Add gateway
                  </button>
                )}
                {local && root && (
                  <button className="icon-btn" title="Refresh project" onClick={reload}>
                    <RefreshCw size={14} />
                  </button>
                )}
              </div>
              <div className="resource-list">
                {matches.map(({ name, detail, icon: Icon, run, disabled, action }) => (
                  <div key={name + detail} className="resource">
                    <div className="resource-icon">
                      <Icon size={16} />
                    </div>
                    <div className="resource-title">
                      <div className="thread-title" title={name}>
                        {name}
                      </div>
                      <div className="thread-title muted" title={detail}>
                        {detail}
                      </div>
                    </div>
                    <button
                      className="setting-button"
                      onClick={run}
                      disabled={disabled}
                      aria-label={action + " " + name}
                    >
                      {action}
                    </button>
                  </div>
                ))}
                {!matches.length && (
                  <div className="panel-empty">
                    {loading
                      ? "Loading…"
                      : (error ??
                        (local && !root
                          ? "Choose a project to browse " + tab.toLowerCase() + "."
                          : query
                            ? "No matching " + tab.toLowerCase()
                            : tab === "Skills"
                              ? "No SKILL.md files found in this project."
                              : tab === "Rules"
                                ? "No project rules found."
                                : "No gateway models configured."))}
                    {local && !root && (
                      <button className="setting-button" onClick={choose}>
                        Choose folder
                      </button>
                    )}
                  </div>
                )}
              </div>
              {local && root && (
                <p className="usage">
                  {truncated ? "The project list is incomplete. " : ""}Attach a file to reference it
                  in your draft. Nothing is sent until you submit.
                </p>
              )}
            </>
          )}
        </div>
      </div>
    </main>
  );
}
