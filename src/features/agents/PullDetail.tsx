import { EdgeCallFailure } from "@usespice/rpc";
import { Fragment, useEffect, useState } from "react";
import { useStoreHandle } from "@usespice/react";
import { ArrowUpRight, File, GitCommitHorizontal, Plus } from "lucide-react";
import { agentStore } from "@/features/agents/store";
import { elapsed } from "@/features/agents/Timeline";
import type { Pull, PullFile, PullDetail as Detail, PullReviewThread } from "@/edges/pulls";
import { PullReview } from "./PullReview";
import {
  inlineLimit,
  readReviewDraft,
  sameLocation,
  updateReviewDraft,
  useReviewDraft,
  type ReviewDraft,
  type ReviewLocation,
} from "./PullReviewDraft";
import { InlineReviewButton, InlineReviewDraft, ReviewThread } from "./PullReviewInline";

export function requestError(error: unknown) {
  if (error instanceof EdgeCallFailure) return error.detail;
  return error instanceof Error ? error.message : "GitHub request failed";
}

export function Stats({ added, removed }: { added: number; removed: number }) {
  return (
    <span className="pr-diffstat">
      <span className="stat-add">+{added}</span>
      <span className="stat-del">−{removed}</span>
    </span>
  );
}

type DiffReview = {
  draft: ReviewDraft;
  editable: boolean;
  edit: (draft: ReviewDraft) => void;
};
type ThreadActions = {
  pullUrl: string;
  addToChat: (url: string) => void;
  disabled: boolean;
};

function Patch({
  patch,
  path,
  review,
  threads,
  actions,
}: {
  patch: string;
  path: string;
  review: DiffReview;
  threads: PullReviewThread[];
  actions: ThreadActions;
}) {
  let before = 0;
  let after = 0;
  let beforeEnd = 0;
  let afterEnd = 0;
  const lines = patch.split("\n", 2001);
  const { draft, editable, edit } = review;
  return (
    <div className="diff-body" tabIndex={0}>
      {lines.slice(0, 2000).map((line, i) => {
        const match = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(line);
        if (match) {
          before = Number(match[1]);
          beforeEnd = before + Number(match[2] ?? 1);
          after = Number(match[3]);
          afterEnd = after + Number(match[4] ?? 1);
        }
        const sign = line[0];
        const hunk = sign !== " " && sign !== "+" && sign !== "-";
        if (!line && i === lines.length - 1) return null;
        const kind = hunk ? "hunk" : sign === "+" ? "add" : sign === "-" ? "del" : "ctx";
        const oldLine = !hunk && sign !== "+" && before < beforeEnd ? before++ : undefined;
        const newLine = !hunk && sign !== "-" && after < afterEnd ? after++ : undefined;
        const location: ReviewLocation | undefined = newLine
          ? { path, side: "RIGHT", line: newLine }
          : sign === "-" && oldLine
            ? { path, side: "LEFT", line: oldLine }
            : undefined;
        const saved = location && draft.comments.find((comment) => sameLocation(comment, location));
        const editor =
          location && draft.editor && sameLocation(draft.editor, location)
            ? draft.editor
            : undefined;
        const here = location
          ? threads.filter(
              (thread) => thread.line === (thread.diffSide === "LEFT" ? oldLine : newLine),
            )
          : [];
        return (
          <Fragment key={i}>
            <div className={"diff-line " + kind}>
              <span className="diff-ln">{oldLine}</span>
              <span className="diff-ln">{newLine}</span>
              {location &&
              editable &&
              !draft.editor &&
              (saved || draft.comments.length < inlineLimit) ? (
                <InlineReviewButton
                  location={location}
                  existing={!!saved}
                  open={() => edit({ ...draft, editor: saved ?? { ...location, body: "" } })}
                />
              ) : (
                <span className="diff-comment-gutter" />
              )}
              <span className="diff-sign">{hunk ? "" : sign}</span>
              <span className="diff-code">{hunk ? line : line.slice(1)}</span>
            </div>
            {here.map((thread, index) => (
              <ReviewThread key={index} thread={thread} {...actions} />
            ))}
            {location && (saved || editor) && (
              <InlineReviewDraft
                editor={editor}
                comment={saved}
                sending={!editable}
                onEdit={(body) => editor && edit({ ...draft, editor: { ...editor, body } })}
                onSave={() =>
                  editor &&
                  edit({
                    ...draft,
                    editor: undefined,
                    comments: saved
                      ? draft.comments.map((comment) =>
                          comment === saved ? { ...editor, body: editor.body.trim() } : comment,
                        )
                      : [...draft.comments, { ...editor, body: editor.body.trim() }],
                  })
                }
                onCancel={() => edit({ ...draft, editor: undefined })}
                onRemove={() =>
                  edit({
                    ...draft,
                    comments: draft.comments.filter((comment) => comment !== saved),
                  })
                }
              />
            )}
          </Fragment>
        );
      })}
      {lines.length > 2000 && (
        <div className="list-row">First 2,000 lines shown. Open GitHub for the rest.</div>
      )}
    </div>
  );
}

function FileCard({
  file,
  initial,
  review,
  threads,
  actions,
}: {
  file: PullFile;
  initial: boolean;
  review: DiffReview;
  threads: PullReviewThread[];
  actions: ThreadActions;
}) {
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
          <Patch patch={file.patch} path={file.path} {...{ review, threads, actions }} />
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

function Events({
  detail: d,
  tab,
  actions,
}: {
  detail: Detail;
  tab: Exclude<Tab, "Changes">;
  actions: ThreadActions;
}) {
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
        <ReviewThread key={i} thread={thread} {...actions} />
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
  addToChat,
  open,
  disabled,
}: {
  repo: string;
  pull: Pull;
  addToChat: (url: string) => void;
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
  const [reviewRevision, reloadReview] = useState(0);
  const [reviewSent, setReviewSent] = useState(false);
  const number = pull.number;
  const head = detail?.headRefOid ?? "";
  const validHead = /^[0-9a-f]{40}$/.test(head);
  const changedHead = !!(pull.oid && detail && pull.oid !== head);
  const unavailable =
    pull.state !== "OPEN"
      ? "This pull request is closed."
      : changedHead
        ? "Refresh to review the latest revision."
        : !validHead
          ? "A full pull request head SHA is required."
          : "";
  const draftKey = `${repo.toLowerCase()}#${number}@${pull.oid ?? head}`;
  const draft = useReviewDraft(draftKey);
  const pullUrl = `https://github.com/${repo}/pull/${number}`;
  const actions = { pullUrl, addToChat, disabled };
  const age = elapsed(Date.parse(pull.updatedAt));

  function editReview(next: ReviewDraft) {
    if (!unavailable && !readReviewDraft(draftKey).sending) updateReviewDraft(draftKey, next);
  }

  function discardReview() {
    if (!readReviewDraft(draftKey).sending) updateReviewDraft(draftKey);
  }

  async function submitReview() {
    const pending = readReviewDraft(draftKey);
    const { decision, body, comments, editor, sending } = pending;
    if (unavailable || editor || sending || pending !== draft) return false;
    updateReviewDraft(draftKey, { ...pending, sending: true, error: undefined });
    setReviewSent(false);
    try {
      await github.submitPullReview({ repo, number, head, decision, body: body.trim(), comments });
    } catch (error) {
      updateReviewDraft(draftKey, { ...pending, sending: false, error: requestError(error) });
      return false;
    }
    updateReviewDraft(draftKey);
    setReviewSent(true);
    reloadReview((value) => value + 1);
    return true;
  }

  useEffect(() => {
    let live = true;
    const timer = window.setTimeout(() => {
      void github.pullDetail({ repo, number }).then(
        (result) => {
          if (live) {
            setDetail(result);
            setError("");
          }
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
  }, [repo, number, github, reviewRevision]);
  useEffect(() => {
    if (!validHead || changedHead) return;
    let live = true;
    const timer = window.setTimeout(() => {
      void github.pullFiles({ repo, number, page, head }).then(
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
  }, [github, repo, number, page, head, validHead, changedHead]);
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
              <PullReview
                repo={repo}
                number={number}
                head={head}
                unavailable={unavailable}
                ownPull={pull.viewerDidAuthor}
                draft={draft}
                edit={editReview}
                discard={discardReview}
                submit={submitReview}
              />
              <button
                className="btn-primary"
                disabled={disabled}
                title="Insert PR link into the current draft"
                onClick={() => addToChat(pullUrl)}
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
        {changedHead && <Note text="The branch changed. Refresh to load the latest revision." />}
        {reviewSent && (
          <div className="row-sub" role="status">
            Review sent to GitHub.
          </div>
        )}
        {!detail && !error && (
          <div role="status" className="row-sub">
            Loading pull request…
          </div>
        )}
        {tab === "Changes" ? (
          <>
            {!changedHead &&
              files.map((f, i) => (
                <FileCard
                  key={f.path}
                  file={f}
                  initial={i < 8}
                  review={{ draft, editable: !unavailable && !draft.sending, edit: editReview }}
                  threads={
                    detail?.reviewThreads.nodes.filter(
                      (thread) => !thread.isOutdated && thread.path === f.path,
                    ) ?? []
                  }
                  actions={actions}
                />
              ))}
            {fileError ? (
              <div role="alert" className="row-sub">
                {fileError}
              </div>
            ) : validHead && !changedHead && loaded < page ? (
              <div className="row-sub">Loading files…</div>
            ) : (
              !changedHead &&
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
          detail && <Events tab={tab} detail={detail} actions={actions} />
        )}
      </div>
    </section>
  );
}
