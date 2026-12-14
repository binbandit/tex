import { useState, useSyncExternalStore, type ComponentProps } from "react";
import { File, Info, Maximize2, Minimize2, PanelRight, Plus, Diff, Search } from "lucide-react";
import type { Gateway, Task } from "@/edges/agents";
import { basename } from "@/features/agents/Sidebar";
import { FindBar } from "@/features/agents/FindBar";
import { Changes, Counts } from "@/features/agents/Changes";
import { FileBrowser, type FileContext } from "@/features/agents/ProjectFiles";
import { menuEvents, clearPointed } from "@/features/agents/menu";
import { names } from "@/features/agents/ModelPicker";
import { modelName } from "@/features/agents/modelName";

const tools = [
  { label: "Changes", icon: Diff },
  { label: "Files", icon: File },
  { label: "Chat info", icon: Info },
] as const;
export type ToolTab = (typeof tools)[number]["label"];

type Review = ComponentProps<typeof Changes>;
type Props = Review &
  FileContext & {
    dismissFind?: () => void;
    tab: ToolTab;
    open: (tab: ToolTab) => void;
    close: () => void;
    task?: Task;
    gateway?: Gateway;
    branch: string | null;
  };

const railSpace = window.matchMedia("(width > 1090px)");
function subscribeRailSpace(update: () => void) {
  railSpace.addEventListener("change", update);
  return () => railSpace.removeEventListener("change", update);
}

export function useRailSpace() {
  return useSyncExternalStore(subscribeRailSpace, () => railSpace.matches);
}

export function WorkspaceToggle({ expanded, toggle }: { expanded: boolean; toggle: () => void }) {
  const label = expanded ? "Hide Apps Panel" : "Show Apps Panel";
  return (
    <button
      type="button"
      className="icon-btn"
      aria-label={label}
      aria-keyshortcuts="Alt+Meta+B"
      aria-expanded={expanded}
      title={label + " (⌥⌘B)"}
      onClick={toggle}
    >
      <PanelRight size={16} />
    </button>
  );
}

export function WorkspaceRail({
  task,
  open,
  changes,
}: {
  task: Task;
  open: (tab: ToolTab) => void;
  changes: Review["changes"];
}) {
  return (
    <aside className="workspace-rail" aria-label="Chat tools">
      <div className="thread-title" title={task.root}>
        On {basename(task.root)}
      </div>
      {tools.map(({ label, icon: Icon }) => (
        <button key={label} className="nav-row" onClick={() => open(label)}>
          <Icon size={16} />
          {label}
          {label === "Changes" && !!changes.length && (
            <span className="changes-stats">
              <Counts changes={changes} />
            </span>
          )}
        </button>
      ))}
    </aside>
  );
}

export function WorkspacePanel({
  tab,
  open,
  close,
  task,
  gateway,
  branch,
  changes,
  busy,
  review,
  dismissFind,
  ...files
}: Props) {
  const [widthRatio, resize] = useState<number>();
  const [large, maximize] = useState(false);
  const [query, setQuery] = useState("");
  const options = tools.filter((t) => task || t.label !== "Chat info");
  const results = options.filter((t) => t.label.toLowerCase().includes(query.toLowerCase().trim()));
  function changeWidth(px: number) {
    resize(Math.max(300, Math.min(px, window.innerWidth)) / window.innerWidth);
  }
  return (
    <aside
      className={"workspace-panel" + (large ? " expanded" : "")}
      style={widthRatio ? { width: `${widthRatio * 100}vw` } : undefined}
      aria-label="Workspace panel"
    >
      <div
        className="panel-sash"
        role="separator"
        tabIndex={0}
        aria-label="Resize workspace panel"
        aria-orientation="vertical"
        onDoubleClick={() => resize(undefined)}
        onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
        onPointerMove={(e) => {
          if (e.currentTarget.hasPointerCapture(e.pointerId))
            changeWidth(window.innerWidth - e.clientX);
        }}
        onKeyDown={(e) => {
          if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
            e.preventDefault();
            changeWidth(
              (e.currentTarget.parentElement?.offsetWidth ?? 0) +
                (e.key === "ArrowLeft" ? 20 : -20),
            );
          }
        }}
      />
      <div className="panel-toolbar" data-tauri-drag-region>
        {options
          .filter((o) => o.label !== "Chat info" || tab === "Chat info")
          .map(({ label, icon: Icon }) => (
            <button
              key={label}
              aria-pressed={tab === label}
              className="panel-tab"
              onClick={() => open(label)}
            >
              <Icon size={16} />
              <span className="thread-title">{label}</span>
            </button>
          ))}
        <button
          className="icon-btn"
          title="Open panel"
          popoverTarget="panel-options"
          onClick={() => setQuery("")}
        >
          <Plus size={16} />
        </button>
        <div
          className="model-menu panel-options"
          id="panel-options"
          popover="auto"
          {...menuEvents}
          onToggle={(e) => {
            clearPointed(e.currentTarget);
            setQuery("");
            if (e.currentTarget.matches(":popover-open"))
              e.currentTarget.querySelector("input")?.focus();
          }}
        >
          <label className="field-search">
            <Search size={14} />
            <input
              autoComplete="off"
              type="search"
              placeholder="Search panels"
              aria-label="Search panels"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </label>
          {results.map(({ label, icon: Icon }) => (
            <button
              key={label}
              className="model-option"
              popoverTarget="panel-options"
              popoverTargetAction="hide"
              onClick={() => open(label)}
            >
              <Icon size={15} />
              {label}
            </button>
          ))}
          {!results.length && <div className="usage">No panels found</div>}
        </div>
        <div className="drag" data-tauri-drag-region />
        <button
          className="icon-btn"
          title={large ? "Restore panel" : "Expand panel"}
          onClick={() => maximize(!large)}
        >
          {large ? <Minimize2 size={15} /> : <Maximize2 size={15} />}
        </button>
        <WorkspaceToggle expanded toggle={close} />
      </div>
      {dismissFind && tab === "Changes" && <FindBar scope="changes" close={dismissFind} />}
      {tab === "Files" ? (
        <FileBrowser
          key={files.root}
          {...files}
          attach={(path) => {
            maximize(false);
            files.attach(path);
          }}
        />
      ) : tab === "Chat info" && task ? (
        <div className="chat-info">
          {Object.entries({
            Project: task.root,
            Branch: branch,
            Agent: names[task.agent],
            Model: modelName(task.model, gateway) || "CLI default",
            Status: task.status,
            "Input tokens": task.inputTokens.toLocaleString(),
            "Output tokens": task.outputTokens.toLocaleString(),
          }).map(
            ([title, value]) =>
              value && (
                <div key={title} className="setting-row">
                  <span>{title}</span>
                  <span>{value}</span>
                </div>
              ),
          )}
        </div>
      ) : (
        <Changes key={task?.id} changes={changes} review={review} busy={busy} />
      )}
    </aside>
  );
}
