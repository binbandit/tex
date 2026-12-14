import { Delegation } from "@/features/agents/Delegation";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useStoreHandle, useStoreValue } from "@usespice/react";
import {
  ArrowLeft,
  ArrowUpRight,
  Ellipsis,
  FileText,
  Inbox as InboxIcon,
  Keyboard,
  PanelLeft,
  PanelRight,
  RefreshCw,
  Terminal,
} from "lucide-react";
import type { Gateway, InboxPreview, Task } from "@/edges/agents";
import { gatewayName } from "@/features/agents/GatewayForm";
import { modelName } from "@/features/agents/modelName";
import { groups, states, type Group, type InboxItem } from "@/features/agents/inboxItems";
import { names } from "@/features/agents/ModelPicker";
import { basename } from "@/features/agents/Sidebar";
import { agentStore } from "@/features/agents/store";
import { elapsed } from "@/features/agents/Timeline";
import { menuEvents } from "@/features/agents/menu";
import "@/app/inbox.css";

interface Props {
  sections: Record<Group, InboxItem[]>;
  open: (task: Task, review: boolean) => void;
  close: () => void;
  shortcuts: () => void;
  restoreSidebar?: () => void;
}

function agentLabel(task: Task, gateway?: Gateway) {
  if (task.agent !== "gateway") return names[task.agent];
  return (gateway ? gatewayName(gateway) : "Disconnected") + " · " + modelName(task.model, gateway);
}

function Request({
  activity,
  task,
  gateway,
}: {
  activity: NonNullable<InboxPreview["activity"]>;
  task: Task;
  gateway?: Gateway;
}) {
  const { args, name } = activity;
  if (activity.handoff) return <Delegation args={args} />;
  const hasCommand =
    typeof args === "object" &&
    args !== null &&
    "command" in args &&
    typeof args.command === "string";
  const extra = hasCommand
    ? Object.fromEntries(Object.entries(args).filter(([key]) => key !== "command"))
    : null;
  const destination = task.agent === "gateway" ? gateway?.url : undefined;
  return (
    <div className="surface-card">
      <div className="card-header">
        <div className="card-header-left">
          <Terminal size={14} />
          {hasCommand ? "Command" : "Tool request"}
        </div>
        <span className="card-header-path" title={task.root}>
          <bdi>{task.root}</bdi>
        </span>
      </div>
      <div className="command-body">
        {hasCommand ? (
          <>
            <span className="command-prompt">$</span>
            {args.command}
            {extra && Object.keys(extra).length > 0 && "\n\n" + JSON.stringify(extra, null, 2)}
          </>
        ) : (
          <>
            {name}
            {"\n"}
            {JSON.stringify(args, null, 2)}
          </>
        )}
      </div>
      <div className="card-footer-note">
        {hasCommand && <>{name} · </>}
        {activity.worker ? (
          <>
            Tool requested by <bdi>{activity.worker}</bdi>.{" "}
            {hasCommand && "The command runs on this Mac."}
          </>
        ) : destination ? (
          <>
            Results go to {destination}.{" "}
            {hasCommand && "Shell commands run unsandboxed on this Mac."}
          </>
        ) : (
          <>This decision applies to this request only. {names[task.agent]} controls execution.</>
        )}
      </div>
    </div>
  );
}

function Details({
  item,
  preview,
  gateway,
  open,
  decide,
  waiting,
}: {
  item: InboxItem;
  preview: InboxPreview;
  gateway?: Gateway;
  open: Props["open"];
  decide: (allow: boolean) => void;
  waiting: boolean;
}) {
  const actions = useStoreHandle(agentStore);
  const { kind, task, count } = item;
  const state = states[kind];
  const agent = agentLabel(task, gateway);
  const age = elapsed(task.updated);
  const review = count > 0 && kind !== "approval" && kind !== "running";
  return (
    <>
      <div className="detail-header">
        <div className="detail-eyebrow">
          <span className={"status-dot " + kind} />
          {state.heading}
          <span className="meta-sep">·</span>
          {age === "now" ? "Just now" : age + " ago"}
        </div>
        <h2 className="detail-title">{task.title}</h2>
      </div>
      <div className="surface-card">
        <div className="meta-grid">
          <div className="meta-cell">
            <span className="meta-label">Project</span>
            <span className="meta-value" title={task.root}>
              {basename(task.root)}
            </span>
            <span className="meta-sub" title={preview.branch ?? task.root}>
              {preview.branch ?? task.root}
            </span>
          </div>
          <div className="meta-cell">
            <span className="meta-label">Agent</span>
            <span className="meta-value" title={agent}>
              {agent}
            </span>
            <span className="meta-sub" title={gateway?.url ?? task.model}>
              {task.agent === "gateway" ? "Direct gateway" : task.model || "Local CLI"} · This Mac
            </span>
          </div>
          <div className="meta-cell">
            <span className="meta-label">Status</span>
            <span className="meta-value">
              {preview.pending > 1 ? preview.pending + " approvals" : state.label}
            </span>
            <span className="meta-sub">Encrypted history</span>
          </div>
        </div>
      </div>
      {preview.activity && <Request activity={preview.activity} task={task} gateway={gateway} />}
      {(kind === "failed" || kind === "running") && (
        <div className="surface-card">
          <div className="card-header">
            <span className="card-header-left">
              <Terminal size={14} />
              {kind === "failed" ? "Run error" : "Latest activity"}
            </span>
            <span title={task.root} className="card-header-path">
              <bdi>{task.root}</bdi>
            </span>
          </div>
          <div className="command-body">
            {preview.latest ||
              (kind === "running" ? "Waiting for the first update…" : "Open the chat for details.")}
          </div>
        </div>
      )}
      {review && (
        <div className="surface-card">
          <div className="card-header">
            <span className="card-header-left">
              <FileText size={14} />
              Changed files ({count})
            </span>
            <span className="card-header-path" title={task.root}>
              <bdi>{task.root}</bdi>
            </span>
          </div>
          {preview.files.map((file) => (
            <div key={file.path} className="file-list-row">
              <span title={file.path} className="file-path">
                {file.path}
              </span>
              <span className="file-stat">
                +{file.added} -{file.removed}
              </span>
            </div>
          ))}
          <div className="card-footer-note">
            {count > preview.files.length &&
              "Showing the first " + preview.files.length + " files. "}
            Changes are already on disk. Review the diff before accepting or reverting edits.
          </div>
        </div>
      )}
      <div className="action-bar">
        <div className="action-group-left">
          {preview.activity && (
            <>
              <button
                className="btn-primary"
                disabled={waiting}
                aria-keyshortcuts="Meta+Enter"
                onClick={(e) => {
                  if (e.detail <= 1) decide(true);
                }}
              >
                Approve
                <span aria-hidden className="kbd-inline">
                  ⌘↵
                </span>
              </button>
              <button
                className="btn-secondary"
                disabled={waiting}
                onClick={(e) => {
                  if (e.detail <= 1) decide(false);
                }}
              >
                Skip
              </button>
            </>
          )}
          {kind === "failed" && (
            <button
              className="btn-secondary"
              title="Clear this failure from Inbox and keep the chat"
              onClick={() => void actions.acknowledgeFailure(task.id, task.updated)}
            >
              Mark as read
            </button>
          )}
          {review && (
            <button className="btn-primary" onClick={() => open(task, true)}>
              Review changes
            </button>
          )}
        </div>
        <button
          className={review || preview.activity ? "btn-ghost" : "btn-primary"}
          onClick={() => open(task, false)}
        >
          Open chat
          <ArrowUpRight size={12} />
        </button>
      </div>
    </>
  );
}

export default function Inbox({ sections, open, close, shortcuts, restoreSidebar }: Props) {
  const actions = useStoreHandle(agentStore);
  const { preview, gateways } = useStoreValue(actions.value);
  const error = useStoreValue(actions.failure);
  const [filter, setFilter] = useState<Group | "all">("all");
  const [inspector, showInspector] = useState(true);
  const all = groups.flatMap((group) => sections[group.key]);
  const rows = filter === "all" ? all : sections[filter];
  const [selected, choose] = useState(rows[0]?.task.id);
  const [decision, setDecision] = useState<{ approval: string; message: string }>();
  const [sending, setSending] = useState(false);
  const queue = useRef<HTMLDivElement>(null);
  useEffect(() => {
    queue.current?.focus({ preventScroll: true });
  }, []);
  const row = rows.find((item) => item.task.id === selected) ?? rows[0];
  const current = inspector ? row?.task.id : undefined;
  const detail = preview?.id === current ? preview : null;
  const activity = detail?.activity;
  useLayoutEffect(() => {
    // A resolved request can remove the focused button or move its row to another group.
    if (document.activeElement === document.body) queue.current?.focus({ preventScroll: true });
  }, [current, row?.kind, activity?.approval, decision]);
  useEffect(() => {
    actions.inspect(current ?? "");
  }, [actions, current]);
  useEffect(() => () => actions.inspect(""), [actions]);
  useEffect(() => {
    if (row && row.task.id !== selected) choose(row.task.id);
  }, [row, selected]);
  const [, tick] = useState(0);
  useEffect(() => {
    const timer = window.setInterval(() => tick((n) => n + 1), 30000);
    return () => window.clearInterval(timer);
  }, []);
  function select(item: InboxItem) {
    setDecision(undefined);
    choose(item.task.id);
    showInspector(true);
  }
  async function decide(allow: boolean) {
    if (!activity || !row || sending || decision?.approval === activity.approval) return;
    setSending(true);
    const { task } = row;
    const result = await actions.respond(task.id, activity.approval, allow);
    setSending(false);
    if (result !== undefined)
      setDecision({
        approval: activity.approval,
        message:
          (allow ? "Approved" : "Skipped") + " · " + basename(task.root) + " · " + task.title,
      });
    else void actions.refresh();
  }
  const filters = [{ key: "all", filter: "All" } as const, ...groups];
  function changeFilter(next: typeof filter) {
    setFilter(next);
    setDecision(undefined);
  }
  return (
    <main
      className="main-canvas inbox"
      aria-label="Agent inbox"
      onKeyDown={(e) => {
        if (
          e.nativeEvent.isComposing ||
          e.defaultPrevented ||
          (e.target instanceof Element && e.target.closest(".menu"))
        )
          return;
        if (e.key === "Enter" && e.metaKey) {
          e.preventDefault();
          if (
            !e.repeat &&
            !decision &&
            activity &&
            e.target instanceof Element &&
            e.target.closest(".queue-item.selected, .btn-primary[aria-keyshortcuts]")
          )
            void decide(true);
          return;
        }
        if (e.ctrlKey || e.altKey || e.metaKey) return;
        if (
          (e.key === "ArrowDown" || e.key === "ArrowUp" || e.key === "j" || e.key === "k") &&
          row
        ) {
          e.preventDefault();
          const step = e.key === "ArrowDown" || e.key === "j" ? 1 : -1;
          const i = (rows.indexOf(row) + step + rows.length) % rows.length;
          const next = rows[i];
          if (next) {
            select(next);
            queue.current?.querySelectorAll<HTMLButtonElement>(".queue-item")[i]?.focus();
          }
        }
      }}
    >
      <header className="canvas-topbar" data-tauri-drag-region>
        <div className="topbar-left">
          {restoreSidebar && (
            <button
              className="icon-btn restore-sidebar"
              title="Show sidebar"
              onClick={restoreSidebar}
            >
              <PanelLeft size={16} />
            </button>
          )}
          <button className="icon-btn inbox-back" title="Back to chat" onClick={close}>
            <ArrowLeft size={16} />
          </button>
          <div className="topbar-title">Inbox</div>
          <div className="filter-chips" role="tablist" aria-label="Filter agent runs">
            {filters.map(({ key, filter: label }, index) => (
              <button
                className={"filter-chip" + (filter === key ? " active" : "")}
                key={key}
                role="tab"
                aria-selected={filter === key}
                onClick={() => changeFilter(key)}
                onKeyDown={(e) => {
                  if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
                  e.preventDefault();
                  const at =
                    (index + (e.key === "ArrowLeft" ? -1 : 1) + filters.length) % filters.length;
                  const next = filters[at];
                  if (next) {
                    changeFilter(next.key);
                    e.currentTarget.parentElement?.querySelectorAll("button")[at]?.focus();
                  }
                }}
              >
                {label}
                <span className="chip-count">
                  {key === "all" ? all.length : sections[key].length}
                </span>
              </button>
            ))}
          </div>
        </div>
        <div className="topbar-right">
          <div className="menu">
            <button className="icon-btn" title="Inbox options" popoverTarget="inbox-options">
              <Ellipsis size={16} />
            </button>
            <div
              id="inbox-options"
              popover="auto"
              className="model-menu panel-options"
              {...menuEvents}
            >
              <button
                className="model-option"
                popoverTarget="inbox-options"
                popoverTargetAction="hide"
                onClick={() => void actions.refresh()}
              >
                <RefreshCw size={14} />
                Refresh Inbox
              </button>
              <button
                className="model-option"
                popoverTarget="inbox-options"
                popoverTargetAction="hide"
                onClick={shortcuts}
              >
                <Keyboard size={14} />
                Keyboard shortcuts
              </button>
              <button className="model-option" onClick={close}>
                <ArrowLeft size={14} />
                Back to chat
              </button>
            </div>
          </div>
          <button
            className="icon-btn"
            title="Toggle inspector"
            aria-pressed={inspector}
            onClick={() => showInspector(!inspector)}
          >
            <PanelRight size={16} />
          </button>
        </div>
      </header>
      <div className="inbox-split">
        <div
          className="queue-pane"
          tabIndex={-1}
          ref={queue}
          role="region"
          aria-label="Agent inbox queue"
        >
          {groups.map((group) => {
            if (filter !== "all" && filter !== group.key) return null;
            const items = sections[group.key];
            if (!items.length) return null;
            return (
              <section className="queue-group" key={group.key}>
                <div className="queue-group-header">
                  <span>{group.label}</span>
                  <span>{items.length}</span>
                </div>
                {items.map((item) => {
                  const { kind, task } = item;
                  const agent = agentLabel(
                    task,
                    gateways.find((g) => g.id === task.gateway),
                  );
                  return (
                    <button
                      className={"queue-item" + (row === item ? " selected" : "")}
                      key={task.id}
                      aria-pressed={row === item}
                      onClick={(event) => {
                        select(item);
                        event.currentTarget.focus({ preventScroll: true });
                      }}
                      onDoubleClick={() => open(task, kind === "review")}
                    >
                      <span className="queue-item-top">
                        <span className="queue-item-title-wrap">
                          <span className={"status-dot " + kind} />
                          <span className="queue-item-title" title={task.title}>
                            {task.title}
                          </span>
                        </span>
                        <span className="queue-item-age">{elapsed(task.updated)}</span>
                      </span>
                      <span className="queue-item-meta">
                        <span className="queue-meta-left">
                          <span title={task.root}>{basename(task.root)}</span>
                          <span className="meta-sep">·</span>
                          <span title={agent}>{agent}</span>
                        </span>
                        <span className={"state-pill " + kind}>{states[kind].label}</span>
                      </span>
                    </button>
                  );
                })}
              </section>
            );
          })}
          {!row && (
            <div className="empty-queue">
              <InboxIcon size={18} />
              <h2 className="detail-title">
                {filter === "all" ? "All caught up" : "No matching runs"}
              </h2>
              <p>
                {filter === "all"
                  ? "Approvals, file reviews, failures and running agents will appear here."
                  : "Try a different filter."}
              </p>
              <button
                className="btn-secondary"
                onClick={filter === "all" ? close : () => changeFilter("all")}
              >
                {filter === "all" ? "Back to chat" : "Show all"}
              </button>
            </div>
          )}
        </div>
        {inspector && (row || error || decision) && (
          <section className="detail-pane" aria-label="Selected item details" key={current}>
            <div className="detail-container">
              {error && (
                <div className="status-banner visible" role="alert">
                  {error}
                </div>
              )}
              {decision && decision.approval !== activity?.approval && (
                <div className="status-banner visible" role="status">
                  {decision.message}
                </div>
              )}
              {row &&
                (detail ? (
                  <Details
                    key={activity?.approval ?? current}
                    item={row}
                    preview={detail}
                    gateway={gateways.find((g) => g.id === row.task.gateway)}
                    open={open}
                    decide={(allow) => void decide(allow)}
                    waiting={sending || (!!activity && decision?.approval === activity.approval)}
                  />
                ) : (
                  !error && <span className="muted">Loading…</span>
                ))}
            </div>
          </section>
        )}
      </div>
    </main>
  );
}
