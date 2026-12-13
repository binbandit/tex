import { useEffect, useRef, useState } from "react";
import { File, Plus } from "lucide-react";
import {
  commands,
  paletteFor,
  shortcut,
  type Command,
  type SearchTab,
} from "@/features/agents/shortcuts";
import type { Task } from "@/edges/agents";
import { names } from "@/features/agents/ModelPicker";
import { useProjectFiles } from "@/features/agents/ProjectFiles";
import { basename } from "@/features/agents/Sidebar";
import { elapsed } from "@/features/agents/Timeline";

const tabs = ["All", "Chats", "Files"] as const;
const maxFiles = 50;

export interface SearchProps {
  tasks: Task[];
  select: (task: Task) => void;
  initial: SearchTab;
  run: (command: Command) => void;
  close: () => void;
  canArchive: boolean;
  project: string;
  attachFile: (path: string) => void;
}

export function Search({
  tasks,
  select,
  run,
  initial,
  close,
  canArchive,
  project,
  attachFile,
}: SearchProps) {
  const [text, setText] = useState("");
  const [tab, setTab] = useState<SearchTab>(initial);
  const [index, highlight] = useState(0);
  const container = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const query = text.toLowerCase().trim();
  const includeChats = tab === "All" || tab === "Chats";
  const includeActions = tab === "All" || tab === "Actions";
  const includeFiles = tab === "Files" || (tab === "All" && !!query && !!project);
  const { paths, loading, error, truncated } = useProjectFiles(includeFiles ? project : "");
  const chatMatches = includeChats
    ? tasks.filter((t) =>
        [t.title, t.root, names[t.agent], t.model].some((v) => v.toLowerCase().includes(query)),
      )
    : [];
  const chats = tab === "All" ? chatMatches.slice(0, 5) : chatMatches;
  const actions = includeActions
    ? commands.filter(
        (c) => (c.label !== "Archive" || canArchive) && c.label.toLowerCase().includes(query),
      )
    : [];
  const matches = query ? paths.filter((path) => path.toLowerCase().includes(query)) : paths;
  const files = matches.slice(0, maxFiles);
  const fileStart = chats.length + actions.length;
  const total = fileStart + files.length;
  const active = Math.min(total - 1, index);
  useEffect(() => {
    container.current
      ?.querySelector('[aria-selected="true"]')
      ?.scrollIntoView({ block: "nearest" });
  }, [active, tab, text]);
  function selectTab(next: typeof tab) {
    setTab(next);
    highlight(0);
    input.current?.focus();
  }
  return (
    <>
      <input
        ref={input}
        role="combobox"
        aria-label="Search chats, files and actions"
        aria-expanded
        aria-controls="search-results"
        aria-activedescendant={active < 0 ? undefined : "result-" + active}
        autoFocus
        autoComplete="off"
        spellCheck={false}
        placeholder={
          tab === "Actions" ? "Search actions..." : "Search chats, files, and actions..."
        }
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          highlight(0);
        }}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          const binding = shortcut(e.nativeEvent);
          const category = paletteFor(binding);
          if (category) {
            e.preventDefault();
            if (category === "All" && tab === "All") close();
            else if (category === "Files" && tab === "Files" && total)
              highlight((active + 1) % total);
            else selectTab(category);
          } else if (
            binding === "⌘ [" ||
            binding === "⌘ ]" ||
            (!text && (binding === "←" || binding === "→"))
          ) {
            e.preventDefault();
            const step = binding === "←" || binding === "⌘ [" ? -1 : 1;
            const current = tabs.findIndex((t) => t === tab);
            selectTab(tabs[(Math.max(0, current) + step + tabs.length) % tabs.length] ?? "All");
          } else if (e.key === "Enter") {
            e.preventDefault();
            const task = chats[active];
            const action = actions[active - chats.length];
            const file = files[active - fileStart];
            if (task) select(task);
            else if (action) run(action.label);
            else if (file) attachFile(file);
          } else if (total && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
            e.preventDefault();
            highlight((active + (e.key === "ArrowUp" ? -1 : 1) + total) % total);
          }
        }}
      />
      <div className="search-tabs">
        {tab === "Actions" && (
          <button className="mode-chip" aria-pressed onClick={() => selectTab("All")}>
            Actions
          </button>
        )}
        {tab !== "Actions" &&
          tabs.map((t) => (
            <button
              key={t}
              className="mode-chip"
              aria-pressed={tab === t}
              onClick={() => selectTab(t)}
            >
              {t}
            </button>
          ))}
        <span className="keys" aria-hidden>
          <kbd>←</kbd>
          <kbd>→</kbd>
        </span>
      </div>
      <div
        ref={container}
        id="search-results"
        className="search-results"
        role="listbox"
        aria-label="Results"
      >
        {includeChats && <div className="usage">Chats</div>}
        {chats.map((task, i) => (
          <button
            className="thread-row"
            key={task.id}
            id={"result-" + i}
            role="option"
            onMouseMove={() => highlight(i)}
            aria-selected={active === i}
            title={task.root}
            onClick={() => select(task)}
          >
            <span className="thread-dot" />
            <span className="thread-title">{task.title}</span>
            <span className="thread-age">
              {task.archived ? "Archived · " : ""}
              {elapsed(task.updated)}
            </span>
          </button>
        ))}
        {!chats.length && includeChats && <p className="usage">No matching chats</p>}
        {includeActions && <div className="usage">{tab === "Actions" ? "Actions" : "Agent"}</div>}
        {actions.map(({ label, icon: Icon, key }, i) => (
          <button
            className="thread-row"
            key={label}
            id={"result-" + (i + chats.length)}
            role="option"
            onMouseMove={() => highlight(i + chats.length)}
            aria-selected={active === i + chats.length}
            onClick={() => run(label)}
          >
            <Icon size={16} />
            {label}
            {key && (
              <span className="keys" aria-hidden>
                {key.split(" ").map((k) => (
                  <kbd key={k}>{k}</kbd>
                ))}
              </span>
            )}
          </button>
        ))}
        {!actions.length && includeActions && <p className="usage">No matching actions</p>}
        {includeFiles && (
          <>
            <div className="usage">Files{project && " · " + basename(project)}</div>
            {!project ? (
              <p className="usage">Open a project in an active chat to attach files.</p>
            ) : (
              !files.length && (
                <p className="usage">
                  {error ?? (loading ? "Loading files…" : "No matching files")}
                </p>
              )
            )}
            {files.map((path, i) => (
              <button
                className="thread-row"
                key={path}
                id={"result-" + (i + fileStart)}
                role="option"
                aria-label={"Attach " + path}
                onMouseMove={() => highlight(i + fileStart)}
                aria-selected={active === i + fileStart}
                title={"Attach " + path}
                onClick={() => attachFile(path)}
              >
                <File size={15} />
                <span className="thread-title">{path}</span>
                <Plus size={14} />
              </button>
            ))}
            {matches.length > maxFiles && (
              <div className="usage">
                Showing the first {maxFiles} matches. Refine your search to see more.
              </div>
            )}
            {truncated && (
              <div className="usage">
                Project list truncated. Use the composer’s plus button for more files.
              </div>
            )}
          </>
        )}
      </div>
    </>
  );
}
