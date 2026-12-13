import { Delegation } from "@/features/agents/Delegation";
import { lazy, Suspense, memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Check, Clock3, Copy, Tag, ChevronRight } from "lucide-react";
import type { Entry, Snapshot } from "@/edges/agents";

const AssistantText = lazy(() => import("@/features/agents/AssistantText"));

export function elapsed(start: number) {
  const minutes = Math.floor((Date.now() - start) / 60000);
  return minutes < 1
    ? "now"
    : minutes < 60
      ? minutes + "m"
      : minutes < 1440
        ? Math.floor(minutes / 60) + "h"
        : Math.floor(minutes / 1440) + "d";
}

function Tool({ item }: { item: Extract<Entry, { kind: "tool" }> }) {
  if (item.name.startsWith("Subagent · ")) return <Delegation item={item} args={item.args} />;
  const args = JSON.stringify(item.args, null, 2);
  return (
    <details>
      <summary className="activity-row">
        <span className="activity-row-left">
          <Tag size={11} />
          <span className="activity-tag">{item.name}</span>
          <span className={"activity-desc " + (item.failed ? "status-failed" : "neutral")}>
            {item.output || args}
          </span>
        </span>
        <ChevronRight size={11} />
      </summary>
      <pre>
        {args}
        {"\n"}
        {item.output}
      </pre>
    </details>
  );
}

function CopyMessage({ text }: { text: string }) {
  const [status, setStatus] = useState<"Copied" | "Copy failed">();
  useEffect(() => {
    if (!status) return;
    const timer = window.setTimeout(() => setStatus(undefined), 1800);
    return () => window.clearTimeout(timer);
  }, [status]);
  return (
    <button
      className="icon-btn"
      title="Copy response"
      aria-label={status ?? "Copy response"}
      onClick={async () => {
        try {
          await navigator.clipboard.writeText(text);
          setStatus("Copied");
        } catch {
          setStatus("Copy failed");
        }
      }}
    >
      {status === "Copied" ? <Check size={14} /> : (status ?? <Copy size={14} />)}
    </button>
  );
}

const Message = memo(function Message({ item }: { item: Entry }) {
  if (item.kind === "user")
    return (
      <div className="msg-user" title={new Date(item.time).toLocaleString()}>
        {item.text}
        {item.files.map((f) => (
          <div className="muted" key={f}>
            {f}
          </div>
        ))}
      </div>
    );
  if (item.kind === "tool") return <Tool item={item} />;
  if (item.kind === "notice") return <div className="notice">{item.text}</div>;
  return (
    <div className="msg-agent">
      <div className="assistant-text">
        <Suspense fallback={item.text}>
          <AssistantText text={item.text} />
        </Suspense>
      </div>
      <div className="msg-agent-meta" title={new Date(item.time).toLocaleString()}>
        <CopyMessage text={item.text} />
        {elapsed(item.time)}
      </div>
    </div>
  );
});

export function Timeline({
  detail,
  respond,
}: {
  detail: Snapshot["detail"];
  respond: (approval: string, allow: boolean) => void;
}) {
  const scroll = useRef<HTMLElement>(null);
  const following = useRef(true);
  const live = detail?.live;
  const activity = live?.activity;
  useLayoutEffect(() => {
    const node = scroll.current;
    if (!node) return;
    const follow = () => {
      if (following.current) node.scrollTop = node.scrollHeight;
    };
    follow();
    const observer = new ResizeObserver(follow);
    observer.observe(node);
    if (node.firstElementChild) observer.observe(node.firstElementChild);
    return () => observer.disconnect();
  }, []);
  useLayoutEffect(() => {
    const node = scroll.current;
    if (!activity?.approval || !node) return;
    following.current = true;
    node.scrollTop = node.scrollHeight;
  }, [activity?.approval]);
  return (
    <section
      className="conversation-scroll"
      aria-label="Agent conversation"
      ref={scroll}
      onScroll={(e) => {
        const node = e.currentTarget;
        following.current = node.scrollHeight - node.clientHeight - node.scrollTop < 50;
      }}
    >
      <div className="messages-feed">
        {detail?.entries.map((entry, i) => (
          <Message item={entry} key={i} />
        ))}
        {live?.text && <Message item={{ kind: "assistant", text: live.text, time: Date.now() }} />}
        {live && !activity && (
          <div role="status" className="tool-line">
            {live.worker ? live.worker + " is working…" : "Working…"}
          </div>
        )}
        {activity && (
          <div className="approval-card" key={activity.approval}>
            <div className="approval-left">
              <div className="approval-status">
                <Clock3 size={12} />
                Waiting for approval
              </div>
              <div className="approval-cmd">{activity.name}</div>
              {activity.handoff ? (
                <Delegation args={activity.args} />
              ) : (
                <>
                  {activity.worker && <div className="muted">{activity.worker}</div>}
                  <pre>{JSON.stringify(activity.args, null, 2)}</pre>
                </>
              )}
            </div>
            <div className="approval-actions">
              <button
                className="btn-reject"
                onClick={(e) => e.detail <= 1 && respond(activity.approval, false)}
              >
                Skip
              </button>
              <button
                className="btn-approve"
                onClick={(e) => e.detail <= 1 && respond(activity.approval, true)}
              >
                Approve
              </button>
            </div>
          </div>
        )}
      </div>
    </section>
  );
}
