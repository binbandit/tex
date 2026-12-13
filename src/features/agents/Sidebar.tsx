import { useLayoutEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  Archive,
  ArchiveRestore,
  Blocks,
  Check,
  Inbox,
  GitPullRequest,
  ListFilter,
  Folder,
  FolderOpen,
  FolderPlus,
  PanelLeft,
  Pencil,
  Plus,
  Search,
  Send,
  Settings,
} from "lucide-react";
import type { Task } from "@/edges/agents";
import { elapsed } from "@/features/agents/Timeline";
import { menuEvents } from "@/features/agents/menu";
import brand from "@/tex.svg";

export const basename = (path: string) => path.split("/").at(-1);
export type Panel =
  | "Settings"
  | "Models"
  | "Skills"
  | "Search"
  | "Connect CLI"
  | "Gateway"
  | "Rename task"
  | "Delete task"
  | "Keyboard shortcuts";
const states = { approval: "Approval", stopped: "Stopped", failed: "Failed", running: "Running" };

function running(t: Task) {
  return t.status === "running" || t.status === "approval";
}

export function useChatList(tasks: Task[], roots: string[]) {
  const [closed, fold] = useState<Set<string>>(() => new Set());
  const [archived, showArchived] = useState(false);
  const [activeOnly, setActiveOnly] = useState(false);
  const [byName, setByName] = useState(false);
  const filtered = tasks.filter(
    (t) => t.archived === archived && (archived || !activeOnly || running(t)),
  );
  if (byName) filtered.sort((a, b) => a.title.localeCompare(b.title));
  const toggle = (path: string) => {
    const next = new Set(closed);
    if (!next.delete(path)) next.add(path);
    fold(next);
  };
  const grouped = new Map<string, Task[]>();
  for (const task of filtered) {
    const group = grouped.get(task.root);
    if (group) group.push(task);
    else grouped.set(task.root, [task]);
  }
  const folders = roots.filter((path) => (!archived && !activeOnly) || grouped.has(path));
  if (byName) folders.sort((a, b) => (basename(a) ?? a).localeCompare(basename(b) ?? b));
  const visible = folders.flatMap((path) => (closed.has(path) ? [] : (grouped.get(path) ?? [])));
  return {
    closed,
    archived,
    showArchived,
    activeOnly,
    setActiveOnly,
    byName,
    setByName,
    folders,
    grouped,
    filtered,
    toggle,
    visible,
  };
}

interface Props {
  id: string;
  list: ReturnType<typeof useChatList>;
  page: "chat" | "customize" | "inbox" | "pulls";
  setPage: (page: Props["page"]) => void;
  attention: number;
  panel: (panel: Panel) => void;
  choose: () => void;
  open: (task: Task) => void;
  archive: (task: Task) => void;
  rename: (task: Task) => void;
  start: (path?: string) => void;
  collapse: () => void;
  back?: () => void;
  forward?: () => void;
}

export function Sidebar({
  id,
  list,
  page,
  setPage,
  attention,
  panel,
  choose,
  open,
  archive,
  rename,
  start,
  collapse,
  back,
  forward,
}: Props) {
  const {
    closed,
    archived,
    showArchived,
    activeOnly,
    setActiveOnly,
    byName,
    setByName,
    folders,
    filtered,
    toggle,
  } = list;
  const [menu, contextMenu] = useState<{ id: string; x: number; y: number; held: boolean }>();
  const rowMenu = useRef<HTMLDivElement>(null);
  const target = menu && filtered.find((t) => t.id === menu.id);
  useLayoutEffect(() => {
    const el = rowMenu.current;
    if (!menu || !el) return;
    const show = () => {
      if (!el.isConnected) return;
      el.showPopover();
      el.style.left = Math.max(4, Math.min(menu.x, window.innerWidth - el.offsetWidth - 4)) + "px";
      el.style.top = Math.max(4, Math.min(menu.y, window.innerHeight - el.offsetHeight - 4)) + "px";
      el.focus();
    };
    // WebKit can dispatch contextmenu on press, then dismiss the new popover on release.
    if (!menu.held) return show();
    const cancel = () => contextMenu(undefined);
    window.addEventListener("pointerup", show, { once: true });
    window.addEventListener("pointercancel", cancel, { once: true });
    return () => {
      window.removeEventListener("pointerup", show);
      window.removeEventListener("pointercancel", cancel);
    };
  }, [menu]);
  return (
    <aside className="sidebar" aria-label="Workspace navigation">
      <div className="window-controls" data-tauri-drag-region>
        <div className="traffic-lights" data-tauri-drag-region />
        <div className="toolbar-icons">
          <button className="icon-btn" title="Toggle sidebar" onClick={collapse}>
            <PanelLeft size={16} />
          </button>
          <button className="icon-btn" title="Search chats (⌘K)" onClick={() => panel("Search")}>
            <Search size={16} />
          </button>
          <button className="icon-btn" title="Back" onClick={back} disabled={!back}>
            <ArrowLeft size={16} />
          </button>
          <button className="icon-btn" title="Forward" onClick={forward} disabled={!forward}>
            <ArrowRight size={16} />
          </button>
        </div>
      </div>
      <div className="sidebar-top">
        <div className="section-group">
          <button
            className={"nav-row" + (!id && !archived && page === "chat" ? " active" : "")}
            onClick={() => {
              showArchived(false);
              start();
            }}
          >
            <Send size={16} />
            New Chat
          </button>
          <button
            className={"nav-row" + (page === "inbox" ? " active" : "")}
            aria-label="Inbox"
            aria-pressed={page === "inbox"}
            aria-description={attention + " chats need attention"}
            title="Inbox (⇧⌘K)"
            onClick={() => setPage(page === "inbox" ? "chat" : "inbox")}
          >
            <Inbox size={16} />
            Inbox{attention > 0 && <span className="nav-count">{attention}</span>}
          </button>
          <button
            className={"nav-row" + (page === "pulls" ? " active" : "")}
            aria-pressed={page === "pulls"}
            title="Pull Requests (⇧⌘R)"
            onClick={() => setPage(page === "pulls" ? "chat" : "pulls")}
          >
            <GitPullRequest size={16} /> Pull Requests
          </button>
          <button
            className={"nav-row" + (archived && page === "chat" ? " active" : "")}
            aria-pressed={archived}
            onClick={() => {
              setPage("chat");
              showArchived(!archived);
            }}
          >
            <Archive size={16} /> Archived
          </button>
          <button
            className={"nav-row" + (page === "customize" ? " active" : "")}
            aria-pressed={page === "customize"}
            onClick={() => setPage(page === "customize" ? "chat" : "customize")}
          >
            <Blocks size={16} /> Customize
          </button>
        </div>
        <div className="section-group">
          <div className="section-header">Projects</div>
          <button className="nav-row" title="Open a project folder" onClick={choose}>
            <Plus size={16} />
            New Project
          </button>
        </div>
        <div className="section-group">
          <div className="section-header">
            <span>{archived ? "Archived chats" : activeOnly ? "In progress" : "Repositories"}</span>
            <div className="section-actions">
              <div className="menu">
                <button
                  className="icon-btn"
                  title="Sidebar filters"
                  popoverTarget="sidebar-filters"
                  onClick={(e) => {
                    const y = Math.min(
                      e.currentTarget.getBoundingClientRect().bottom + 4,
                      window.innerHeight - 156,
                    );
                    const target = e.currentTarget.popoverTargetElement;
                    if (target instanceof HTMLElement)
                      target.style.setProperty("--filter-y", y + "px");
                  }}
                >
                  <ListFilter size={14} />
                </button>
                <div className="model-menu sidebar-filters" id="sidebar-filters" popover="auto">
                  <div className="usage">Chat ordering</div>
                  <button
                    className="model-option"
                    aria-pressed={!byName}
                    onClick={() => setByName(false)}
                  >
                    Recent first {!byName && <Check size={14} aria-hidden />}
                  </button>
                  <button
                    className="model-option"
                    aria-pressed={byName}
                    onClick={() => setByName(true)}
                  >
                    Alphabetical {byName && <Check size={14} aria-hidden />}
                  </button>
                  {!archived && (
                    <button
                      className="model-option"
                      aria-pressed={activeOnly}
                      onClick={() => setActiveOnly(!activeOnly)}
                    >
                      In progress only {activeOnly && <Check size={14} aria-hidden />}
                    </button>
                  )}
                </div>
              </div>
              <button className="icon-btn" title="Add folder" onClick={choose}>
                <FolderPlus size={14} />
              </button>
            </div>
          </div>
          {folders.map((path) => {
            const group = list.grouped.get(path) ?? [];
            return (
              <div key={path} className="folder-group">
                <div className="folder-head">
                  <button
                    className="folder-row"
                    aria-expanded={!closed.has(path)}
                    title={path}
                    onClick={() => toggle(path)}
                  >
                    {closed.has(path) ? <Folder size={16} /> : <FolderOpen size={16} />}
                    <span className="thread-title">{basename(path)}</span>
                  </button>
                  <button
                    className="icon-btn new-here"
                    title={"New chat in " + path}
                    onClick={() => start(path)}
                  >
                    <Plus size={14} />
                  </button>
                </div>
                {!closed.has(path) && (
                  <div className="thread-list">
                    {group.map((task) => (
                      <div className="thread-item" key={task.id}>
                        <button
                          className={
                            "thread-row" + (page === "chat" && id === task.id ? " active" : "")
                          }
                          onClick={() => open(task)}
                          onContextMenu={(e) => {
                            e.preventDefault();
                            const pos = e.currentTarget.getBoundingClientRect();
                            contextMenu({
                              id: task.id,
                              held: e.buttons !== 0,
                              x: e.clientX || pos.left + 10,
                              y: e.clientY || pos.bottom,
                            });
                          }}
                          onKeyDown={(e) => {
                            if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
                            e.preventDefault();
                            const rows = Array.from(
                              e.currentTarget
                                .closest("aside")
                                ?.querySelectorAll<HTMLButtonElement>(".thread-row") ?? [],
                            );
                            rows[
                              rows.indexOf(e.currentTarget) + (e.key === "ArrowDown" ? 1 : -1)
                            ]?.focus();
                          }}
                          title={task.title + " · " + (task.model || task.agent)}
                        >
                          <span className="thread-dot" />
                          <span className="thread-title">{task.title}</span>
                          <span className={"thread-age status-" + task.status}>
                            {task.status === "complete"
                              ? elapsed(task.updated)
                              : states[task.status]}
                          </span>
                        </button>
                        {!running(task) && (
                          <div className="row-actions">
                            <button
                              className="icon-btn"
                              title="Rename chat"
                              onClick={() => rename(task)}
                            >
                              <Pencil size={13} />
                            </button>
                            <button
                              className="icon-btn"
                              title={task.archived ? "Restore chat" : "Archive chat"}
                              onClick={() => archive(task)}
                            >
                              {task.archived ? <ArchiveRestore size={14} /> : <Archive size={14} />}
                            </button>
                          </div>
                        )}
                      </div>
                    ))}
                    {!group.length && <div className="empty-folder">No chats yet</div>}
                  </div>
                )}
              </div>
            );
          })}
          {!folders.length && (
            <div className="muted inset">
              {archived
                ? "No archived chats"
                : activeOnly
                  ? "No chats in progress"
                  : "No repositories yet"}
            </div>
          )}
        </div>
      </div>
      {target && (
        <div
          className="model-menu chat-context"
          id="chat-context"
          role="menu"
          aria-label="Chat actions"
          tabIndex={-1}
          ref={rowMenu}
          popover="auto"
          {...menuEvents}
          onToggle={(e) => {
            if (!e.currentTarget.matches(":popover-open")) contextMenu(undefined);
          }}
          onClick={(e) => {
            if (e.target instanceof Element && e.target.closest("button")) contextMenu(undefined);
          }}
        >
          <button role="menuitem" className="model-option" onClick={() => open(target)}>
            <Send size={14} />
            Open Chat
          </button>
          <button role="menuitem" className="model-option" onClick={() => start(target.root)}>
            <Plus size={14} />
            New Chat Here
          </button>
          <button
            role="menuitem"
            className="model-option"
            disabled={running(target)}
            onClick={() => rename(target)}
          >
            <Pencil size={14} />
            Rename
          </button>
          <button
            role="menuitem"
            className="model-option"
            disabled={running(target)}
            onClick={() => archive(target)}
          >
            {target.archived ? (
              <>
                <ArchiveRestore size={14} />
                Restore
              </>
            ) : (
              <>
                <Archive size={14} />
                Archive
              </>
            )}
          </button>
        </div>
      )}
      <div className="sidebar-bottom">
        <button className="user-row" aria-label="Settings" onClick={() => panel("Settings")}>
          <span className="user-left">
            <img src={brand} alt="" width={18} height={18} />
            Tex
          </span>
          <Settings size={16} />
        </button>
      </div>
    </aside>
  );
}
