import { useEffect, useState } from "react";
import { useStoreHandle } from "@usespice/react";
import { ArrowUpRight, File, GitCommitHorizontal, Plus } from "lucide-react";
import { agentStore } from "@/features/agents/store";
import { elapsed } from "@/features/agents/Timeline";
import type { Pull, PullFile, PullDetail as Detail } from "@/edges/pulls";

export function requestError(error: unknown) {
  return error instanceof Error
    ? error.message.replace(/^edge\/[a-z-]+: /, "")
    : "GitHub request failed";
}

export function Stats({ added, removed }: { added: number; removed: number }) {
  return (
    <span className="pr-diffstat">
      <span className="stat-add">+{added}</span>
      <span className="stat-del">−{removed}</span>
    </span>
  );
}

function Patch({ patch }: { patch: string }) {
  let before = 0,
    after = 0;
  const lines = patch.split("\n", 2001);
  return (
    <div className="diff-body" tabIndex={0}>
      {lines.slice(0, 2000).map((line, i) => {
        const match = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
        if (match) {
          before = Number(match[1]);
          after = Number(match[2]);
        }
        const hunk = !!match || line.startsWith("\\");
        const sign = hunk ? "" : line[0];
        const kind = hunk ? "hunk" : sign === "+" ? "add" : sign === "-" ? "del" : "ctx";
        return (
          <div key={i} className={"diff-line " + kind}>
            <span className="diff-ln">{!hunk && sign !== "+" && before++}</span>
            <span className="diff-ln">{!hunk && sign !== "-" && after++}</span>
            <span className="diff-sign">{sign}</span>
            <span className="diff-code">{hunk ? line : line.slice(1)}</span>
          </div>
        );
      })}
      {lines.length > 2000 && (
        <div className="list-row">First 2,000 lines shown. Open GitHub for the rest.</div>
      )}
    </div>
  );
}

function FileCard({ file, initial }: { file: PullFile; initial: boolean }) {
  const [expanded, setExpanded] = useState(initial);
  return (
    <section className="surface-card">
      <button
        className="card-header"
        aria-expanded={expanded}
        onClick={() => setExpanded(!expanded)}
      >
        <span className="card-header-left">
          <File size={14} />
          <span className="file-path-mono" title={file.path}>
            {file.previous && file.previous + " → "}
            {file.path}
          </span>
        </span>
        <Stats added={file.added} removed={file.removed} />
      </button>
      {expanded &&
        (file.patch ? (
          <Patch patch={file.patch} />
        ) : (
          <div className="list-row row-sub">No text patch returned. View this file on GitHub.</div>
        ))}
    </section>
  );
}

const tabs = ["Changes", "Reviews", "Checks", "Commits", "Activity"] as const;
type Tab = (typeof tabs)[number];

function Note({ text }: { text: string }) {
  return <div className="list-row row-sub">{text}</div>;
}
function readable(value: string) {
  return value.toLowerCase().replaceAll("_", " ");
}

function Events({ detail: d, tab }: { detail: Detail; tab: Exclude<Tab, "Changes"> }) {
  const checks = d.checks?.nodes ?? [];
  const collection = {
    Reviews: d.reviews,
    Checks: d.checks,
    Commits: d.commits,
    Activity: d.comments,
  }[tab];
  const notes = tab === "Reviews" ? d.reviews.nodes : d.comments.nodes;
  const threads = tab === "Reviews" ? d.reviewThreads.nodes : [];
  return (
    <div className="surface-card">
      {!collection?.nodes.length && !threads.length && (
        <Note
          text={
            tab === "Activity" ? "No conversation comments." : "No " + tab.toLowerCase() + " yet."
          }
        />
      )}
      {tab === "Checks" &&
        checks.map((check, i) => {
          const state = "context" in check ? check.state : (check.conclusion ?? check.status);
          const tone =
            state === "SUCCESS"
              ? "pass"
              : ["ERROR", "FAILURE", "TIMED_OUT", "ACTION_REQUIRED"].includes(state)
                ? "failed"
                : ["SKIPPED", "NEUTRAL"].includes(state)
                  ? "muted"
                  : "warn";
          return (
            <div key={i} className="list-row">
              <div className="row-title-line">
                <span className={"status-dot " + tone} />
                {"context" in check ? check.context : check.name}
              </div>
              <span className="row-mono">{readable(state)}</span>
            </div>
          );
        })}
      {tab === "Commits" &&
        d.commits.nodes.map(({ commit }) => (
          <div className="list-row" key={commit.oid}>
            <div className="row-main">
              <div className="row-title-line">
                <GitCommitHorizontal size={14} />
                {commit.messageHeadline}
              </div>
              <span className="row-sub">
                {commit.author?.name ?? "Unknown"} ·{" "}
                {new Date(commit.committedDate).toLocaleString()}
              </span>
            </div>
            <span className="row-mono" title={commit.oid}>
              {commit.oid.slice(0, 7)}
            </span>
          </div>
        ))}
      {(tab === "Reviews" || tab === "Activity") &&
        notes.map((note, i) => (
          <div className="list-row" key={i}>
            <div className="row-main">
              <div className="row-title-line">
                @{note.author?.login ?? "ghost"}{" "}
                {tab === "Reviews" && readable(d.reviews.nodes[i]?.state ?? "")}
              </div>
              {note.bodyText && <div className="row-sub">{note.bodyText}</div>}
            </div>
            <span className="row-mono">{elapsed(Date.parse(note.createdAt))}</span>
          </div>
        ))}
      {threads.map((thread, i) => (
        <div key={i} className="list-row">
          <div className="row-main">
            <div className="row-title-line">
              {thread.path}
              {thread.line && " L" + thread.line} · {thread.isResolved ? "Resolved" : "Unresolved"}
            </div>
            {thread.comments.totalCount > thread.comments.nodes.length && (
              <div className="row-sub">Latest 10 comments</div>
            )}
            {thread.comments.nodes.map((comment, j) => (
              <div className="row-sub" key={j}>
                @{comment.author?.login ?? "ghost"} · {comment.bodyText}
              </div>
            ))}
          </div>
        </div>
      ))}
      {((collection && collection.totalCount > collection.nodes.length) ||
        (tab === "Reviews" && d.reviewThreads.totalCount > threads.length)) && (
        <Note text="Showing a subset. Open GitHub for the full history." />
      )}
    </div>
  );
}

export function PullDetail({
  repo,
  pull,
  add,
  open,
  disabled,
}: {
  repo: string;
  pull: Pull;
  add: () => void;
  open: () => void;
  disabled: boolean;
}) {
  const { github } = useStoreHandle(agentStore);
  const [detail, setDetail] = useState<Detail>();
  const [tab, setTab] = useState<Tab>("Changes");
  const [page, setPage] = useState(1);
  const [files, setFiles] = useState<PullFile[]>([]);
  const [error, setError] = useState("");
  const [fileError, setFileError] = useState("");
  const [loaded, setLoaded] = useState(0);
  const number = pull.number;
  const age = elapsed(Date.parse(pull.updatedAt));
  useEffect(() => {
    let live = true;
    const timer = window.setTimeout(() => {
      void github.pullDetail({ repo, number }).then(
        (result) => {
          if (live) setDetail(result);
        },
        (error) => {
          if (live) setError(requestError(error));
        },
      );
    }, 150);
    return () => {
      clearTimeout(timer);
      live = false;
    };
  }, [repo, number, github]);
  useEffect(() => {
    let live = true;
    const timer = window.setTimeout(() => {
      void github.pullFiles({ repo, number, page }).then(
        (result) => {
          if (!live) return;
          setFiles((old) => [...old, ...result]);
          setLoaded(page);
          if (!result.length) setFileError("No more files returned by GitHub.");
        },
        (error) => {
          if (live) setFileError(requestError(error));
        },
      );
    }, 150);
    return () => {
      clearTimeout(timer);
      live = false;
    };
  }, [github, repo, number, page]);
  const checks = detail?.checks;
  const counts = {
    Changes: detail?.changedFiles,
    Reviews: detail?.reviews.totalCount,
    Checks: checks?.totalCount ?? 0,
    Commits: detail?.commits.totalCount,
    Activity: detail?.comments.totalCount,
  };
  const state =
    pull.state === "MERGED"
      ? "Merged"
      : pull.state === "CLOSED"
        ? "Closed"
        : pull.isDraft
          ? "Draft"
          : "Open";
  return (
    <section className="detail-pane" aria-label="Pull request details">
      <div className="detail-container">
        <div className="detail-header">
          <div className="detail-header-top">
            <div className="detail-eyebrow">
              <span className={"blocker-pill " + (state === "Open" ? "pass" : "")}>{state}</span>
              <span title={repo}>{repo.split("/")[1]}</span>
              <button className="pr-num" onClick={open}>
                #{number}
              </button>
              <span className="branch-pill">
                {pull.headRefName} → {pull.baseRefName}
              </span>
              <span>
                @{pull.author?.login ?? "ghost"} · {age === "now" ? "just now" : age + " ago"}
              </span>
            </div>
            <div className="detail-actions">
              <button
                className="btn-primary"
                disabled={disabled}
                title="Insert PR link into the current draft"
                onClick={add}
              >
                <Plus size={12} />
                Add to Chat
              </button>
              <button className="btn-ghost" onClick={open}>
                GitHub <ArrowUpRight size={12} />
              </button>
            </div>
          </div>
          <h2 className="detail-title">{pull.title}</h2>
          {detail?.bodyText && (
            <p className={"detail-summary" + (tab === "Activity" ? "" : " intro")}>
              {detail.bodyText}
            </p>
          )}
        </div>
        <div className="detail-tabs">
          <div className="tab-list" role="tablist" aria-label="Pull request sections">
            {tabs.map((name, index) => (
              <button
                key={name}
                role="tab"
                aria-selected={tab === name}
                tabIndex={tab === name ? 0 : -1}
                className={"tab-btn" + (tab === name ? " active" : "")}
                onClick={() => setTab(name)}
                onKeyDown={(e) => {
                  if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
                  e.preventDefault();
                  const next =
                    (index + (e.key === "ArrowRight" ? 1 : -1) + tabs.length) % tabs.length;
                  const target = tabs[next];
                  if (target) setTab(target);
                  e.currentTarget.parentElement?.querySelectorAll("button")[next]?.focus();
                }}
              >
                {name}
                {detail && <span className="tab-count">{counts[name]}</span>}
              </button>
            ))}
          </div>
          <Stats added={pull.additions} removed={pull.deletions} />
        </div>
        {error && (
          <div role="alert" className="row-sub">
            {error}
          </div>
        )}
        {pull.oid && detail && pull.oid !== detail.headRefOid && (
          <Note text="The branch changed. Refresh to load the latest revision." />
        )}
        {!detail && !error && (
          <div role="status" className="row-sub">
            Loading pull request…
          </div>
        )}
        {tab === "Changes" ? (
          <>
            {files.map((f, i) => (
              <FileCard key={f.path} file={f} initial={i < 8} />
            ))}
            {fileError ? (
              <div role="alert" className="row-sub">
                {fileError}
              </div>
            ) : loaded < page ? (
              <div className="row-sub">Loading files…</div>
            ) : (
              detail &&
              detail.changedFiles > files.length &&
              (page < 100 ? (
                <button className="btn-ghost load-more" onClick={() => setPage(page + 1)}>
                  Show more files
                </button>
              ) : (
                <Note text="View remaining files on GitHub." />
              ))
            )}
          </>
        ) : (
          detail && <Events tab={tab} detail={detail} />
        )}
      </div>
    </section>
  );
}
