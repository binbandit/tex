import { useState } from "react";
import { Files } from "lucide-react";
import type { Change } from "@/edges/agents";

export function Counts({ changes }: { changes: Change[] }) {
  return (
    <>
      <span className="diff-add">+{changes.reduce((n, c) => n + c.added, 0)}</span>
      <span className="diff-del">-{changes.reduce((n, c) => n + c.removed, 0)}</span>
    </>
  );
}
export function Changes({
  changes,
  busy,
  review,
}: {
  changes: Change[];
  busy: boolean;
  review: (path: string, revert: boolean) => void;
}) {
  const [selected, select] = useState("");
  const active = changes.find((c) => c.path === selected) ?? changes[0];
  const [confirm, setConfirm] = useState("");
  return (
    <section className="changes-panel" aria-label="File changes for review">
      <div className="changes-header">
        <div className="changes-title-group">
          <Files size={14} />
          <span className="changes-title">Pending review</span>
          {!!changes.length && (
            <span className="changes-stats">
              <Counts changes={changes} />
            </span>
          )}
        </div>
        {active && (
          <button
            className="btn-accept-all"
            disabled={busy || !active}
            onClick={() => review("", false)}
          >
            Accept all
          </button>
        )}
      </div>
      {!active ? (
        <div className="panel-empty">
          {busy ? "Changes will appear when this run finishes." : "No pending changes"}
        </div>
      ) : (
        <>
          <div className="file-list">
            {changes.map((c) => (
              <button
                key={c.path}
                onClick={(event) => {
                  event.currentTarget.focus({ preventScroll: true });
                  select(c.path);
                  setConfirm("");
                }}
                className={"file-row" + (c === active ? " active" : "")}
              >
                <span className="file-name" title={c.path}>
                  {c.path}
                </span>
                <span className="file-meta">
                  <Counts changes={[c]} />
                </span>
              </button>
            ))}
          </div>
          <div
            className="diff-viewer"
            role="region"
            tabIndex={0}
            aria-label="File diff"
            key={active.path}
          >
            {active.patch.split("\n").map((line, i) =>
              line.startsWith("@@") ? (
                <div className="diff-hunk" key={i}>
                  {line}
                </div>
              ) : (
                <div
                  className={
                    "diff-line " +
                    (line.startsWith("+") ? "add" : line.startsWith("-") ? "del" : "ctx")
                  }
                  key={i}
                >
                  <span className="diff-sign">{line[0]}</span>
                  <span>{line.slice(1)}</span>
                </div>
              ),
            )}
          </div>
          <div className="diff-footer">
            <span className="diff-file-label">
              {confirm === active.path ? "Restore pre-run contents?" : active.path}
            </span>
            <div className="diff-actions">
              {confirm === active.path ? (
                <>
                  <button className="btn-file-discard" onClick={() => setConfirm("")}>
                    Cancel
                  </button>
                  <button
                    className="btn-file-accept"
                    disabled={busy}
                    onClick={() => {
                      setConfirm("");
                      review(active.path, true);
                    }}
                  >
                    Revert file
                  </button>
                </>
              ) : (
                <>
                  <button
                    className="btn-file-discard"
                    disabled={busy}
                    onClick={() => setConfirm(active.path)}
                  >
                    Revert
                  </button>
                  <button
                    className="btn-file-accept"
                    disabled={busy}
                    onClick={() => review(active.path, false)}
                  >
                    Accept
                  </button>
                </>
              )}
            </div>
          </div>
        </>
      )}
    </section>
  );
}
