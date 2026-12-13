import { useEffect, useRef, useState } from "react";
import { useStoreHandle } from "@usespice/react";
import {
  ArrowLeft,
  ArrowUpRight,
  ChevronDown,
  Copy,
  Folder,
  GitPullRequest,
  PanelLeft,
  PanelRight,
  Plus,
  RefreshCw,
  Search,
  X,
} from "lucide-react";
import { agentStore } from "@/features/agents/store";
import { elapsed } from "@/features/agents/Timeline";
import { basename } from "@/features/agents/Sidebar";
import { PullDetail, requestError, Stats } from "@/features/agents/PullDetail";
import type { Pull } from "@/edges/pulls";
import type { Task } from "@/edges/agents";
import "@/app/pulls.css";

type Props = {
  root: string;
  roots: string[];
  tasks: Task[];
  add: (url: string) => void;
  close: () => void;
  disabled: boolean;
  restoreSidebar?: () => void;
};
const groups = ["Needs attention", "Queued", "Ready", "Draft", "Closed", "Merged"] as const;
function group(p: Pull) {
  if (p.state === "MERGED") return "Merged";
  if (p.state === "CLOSED") return "Closed";
  if (p.isDraft) return "Draft";
  if (p.isInMergeQueue) return "Queued";
  if (
    p.mergeable === "CONFLICTING" ||
    p.reviewDecision === "CHANGES_REQUESTED" ||
    p.reviewDecision === "REVIEW_REQUIRED" ||
    (p.checks && p.checks !== "SUCCESS")
  )
    return "Needs attention";
  return "Ready";
}
function Blockers({ pull: p }: { pull: Pull }) {
  const status = group(p);
  if (status === "Closed" || status === "Merged")
    return <span className="blocker-pill">{status}</span>;
  return (
    <>
      {(status === "Queued" || status === "Draft") && (
        <span className="blocker-pill">{status}</span>
      )}
      {p.mergeable === "CONFLICTING" && <span className="blocker-pill failed">Conflicts</span>}
      {p.checks &&
        (p.checks === "SUCCESS" ? (
          <span className="blocker-pill pass">Checks passed</span>
        ) : ["ERROR", "FAILURE"].includes(p.checks) ? (
          <span className="blocker-pill failed">Checks failed</span>
        ) : (
          <span className="blocker-pill warn">Checks running</span>
        ))}
      {p.reviewDecision === "APPROVED" && <span className="blocker-pill pass">Approved</span>}
      {p.reviewDecision === "CHANGES_REQUESTED" && (
        <span className="blocker-pill warn">Changes requested</span>
      )}
      {p.reviewDecision === "REVIEW_REQUIRED" && (
        <span className="blocker-pill warn">Review required</span>
      )}
      {status === "Ready" && !p.checks && !p.reviewDecision && p.mergeable !== "CONFLICTING" && (
        <span className="blocker-pill pass">Open</span>
      )}
    </>
  );
}

function Repository({
  root,
  roots,
  repo,
  select,
}: {
  root: string;
  roots: string[];
  repo: string;
  select: (repo: string) => void;
}) {
  const actions = useStoreHandle(agentStore);
  const [path, setPath] = useState(root);
  const [input, setInput] = useState(repo);
  const [message, setMessage] = useState("");
  const [edited, edit] = useState(!!repo);
  useEffect(() => {
    if (!path || edited) return;
    let active = true;
    void actions.github.githubOrigin({ root: path }).then(
      (remote) => {
        if (!active) return;
        setInput(remote ?? "");
        if (!remote) setMessage("No GitHub origin found. Enter a repository below.");
      },
      (e) => {
        if (active) setMessage(requestError(e));
      },
    );
    return () => {
      active = false;
    };
  }, [actions, path, edited]);
  function choose(value: string) {
    if (path === value && !edited) return;
    setPath(value);
    setMessage("");
    setInput("");
    edit(false);
  }
  return (
    <form
      className="repo-form"
      onSubmit={(e) => {
        e.preventDefault();
        const repo = input
          .trim()
          .replace(/^https:\/\/github\.com\//i, "")
          .replace(/\/$/, "")
          .replace(/\.git$/, "");
        if (!/^[\w.-]+\/[\w.-]+$/.test(repo)) {
          setMessage("Enter an owner/repository on github.com.");
          return;
        }
        select(repo);
      }}
    >
      <span className="row-sub">
        Read pull requests from github.com with your signed-in GitHub CLI.
      </span>
      {roots.length > 0 && (
        <select
          className="repo-input"
          aria-label="Project for pull requests"
          value={path}
          onChange={(e) => choose(e.target.value)}
        >
          <option value="">Select a local project</option>
          {[...new Set([...roots, path])].filter(Boolean).map((r) => (
            <option key={r} value={r}>
              {basename(r)} · {r}
            </option>
          ))}
        </select>
      )}
      <button
        type="button"
        className="repo-option"
        onClick={async () => {
          const dir = await actions.folder();
          if (dir) choose(dir);
          else if (dir === undefined) setMessage(actions.failure.get());
        }}
      >
        <Folder size={13} /> Choose project folder…
      </button>
      <input
        className="repo-input"
        aria-label="GitHub repository"
        autoComplete="off"
        autoCapitalize="off"
        spellCheck={false}
        placeholder="owner/repository"
        value={input}
        onChange={(e) => {
          edit(true);
          setInput(e.target.value);
          setMessage("");
        }}
      />
      {message && (
        <span className="row-sub" role="status">
          {message}
        </span>
      )}
      <button className="btn-primary" disabled={!input.trim()}>
        Load pull requests
      </button>
    </form>
  );
}

export default function PullRequests({
  root,
  roots,
  tasks,
  add,
  close,
  disabled,
  restoreSidebar,
}: Props) {
  const { github } = useStoreHandle(agentStore);
  const [repo, setRepo] = useState("");
  const [picker, setPicker] = useState(false);
  const [revision, refresh] = useState(0);
  const [page, setPage] = useState("");
  const [next, setNext] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [pulls, setPulls] = useState<Pull[]>([]);
  const [mine, setMine] = useState(false);
  const [query, search] = useState("");
  const [selected, select] = useState<number>();
  const [details, inspect] = useState(true);
  const [menu, setMenu] = useState<{ number: number; x: number; y: number }>();
  const [notice, notify] = useState("");
  const list = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!repo) return;
    let active = true;
    setError("");
    setLoading(true);
    void github
      .pulls({ repo, cursor: page })
      .then(
        (data) => {
          if (!active) return;
          setPulls((old) =>
            page
              ? [...old, ...data.nodes.filter((p) => !old.some((x) => x.number === p.number))]
              : data.nodes,
          );
          setNext(data.pageInfo.hasNextPage ? data.pageInfo.endCursor : null);
        },
        (err) => {
          if (active) setError(requestError(err));
        },
      )
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [github, repo, page, revision]);
  useEffect(() => {
    if (!picker && !menu) return;
    menuRef.current?.querySelector("button")?.focus();
    function outside(e: PointerEvent) {
      if (e.target instanceof Element && !e.target.closest(".pulls .repo-picker,.pr-context")) {
        setMenu(undefined);
        setPicker(false);
      }
    }
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [picker, menu]);
  useEffect(() => {
    if (!notice) return;
    const id = window.setTimeout(() => notify(""), 2500);
    return () => window.clearTimeout(id);
  }, [notice]);
  function load(name: string) {
    setMenu(undefined);
    setPicker(false);
    setPage("");
    setNext(null);
    setPulls([]);
    setLoading(true);
    setError("");
    if (name !== repo) {
      select(undefined);
      search("");
      setMine(false);
    }
    setRepo(name);
    refresh((x) => x + 1);
  }
  function url(number: number) {
    return "https://github.com/" + repo + "/pull/" + number;
  }
  async function copy(number: number) {
    setMenu(undefined);
    try {
      await navigator.clipboard.writeText(url(number));
      notify("Copied pull request link");
    } catch {
      notify("Could not copy link");
    }
  }
  async function open(number: number) {
    setMenu(undefined);
    try {
      await github.openPull({ repo, number });
    } catch (error) {
      notify(requestError(error));
    }
  }
  const filter = query.toLowerCase().trim();
  const mineCount = pulls.filter((p) => p.viewerDidAuthor).length;
  const matching = pulls.filter((p) => {
    if (mine && !p.viewerDidAuthor) return false;
    if (!filter) return true;
    const link = url(p.number);
    return (
      [
        p.title,
        "#" + p.number,
        p.baseRefName,
        p.headRefName,
        "@" + (p.author?.login ?? ""),
        link,
      ].some((text) => text.toLowerCase().includes(filter)) ||
      tasks.some(
        (t) =>
          !t.archived &&
          t.title.toLowerCase().includes(filter) &&
          t.title.split(/\s+/).includes(link),
      )
    );
  });
  const sections = groups.map((name) => ({
    name,
    items: matching.filter((p) => group(p) === name),
  }));
  const rows = sections.flatMap((section) => section.items);
  const current = rows.find((p) => p.number === selected) ?? rows[0];
  function choose(p: Pull) {
    select(p.number);
    inspect(true);
    setMenu(undefined);
  }
  return (
    <main
      className="main-canvas pulls"
      aria-label="Pull requests"
      onKeyDown={(e) => {
        if (e.key === "Escape" && (menu || picker)) {
          e.preventDefault();
          setMenu(undefined);
          setPicker(false);
          return;
        }
        if (menu || picker || e.ctrlKey || e.altKey || e.metaKey || e.nativeEvent.isComposing)
          return;
        const target = e.target;
        if (!(target instanceof Element) || !target.closest(".list-pane") || !current) return;
        const i = rows.indexOf(current);
        const field = target.closest("input");
        if (field && e.key === "Enter") {
          e.preventDefault();
          choose(current);
          list.current?.querySelectorAll<HTMLButtonElement>(".pr-select")[i]?.focus();
          return;
        }
        let at: number;
        if (e.key === "ArrowDown") at = field ? 0 : i + 1;
        else if (e.key === "ArrowUp") at = field ? rows.length - 1 : i - 1;
        else if (!field && e.key === "Home") at = 0;
        else if (!field && e.key === "End") at = rows.length - 1;
        else return;
        e.preventDefault();
        const next = rows[at];
        if (next) {
          choose(next);
          list.current?.querySelectorAll<HTMLButtonElement>(".pr-select")[at]?.focus();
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
          <button className="icon-btn pr-back" title="Back to chat" onClick={close}>
            <ArrowLeft size={16} />
          </button>
          <h1 className="topbar-title">Pull Requests</h1>
          {repo && (
            <>
              <div className="filter-chips">
                <button
                  className={"filter-chip" + (!mine ? " active" : "")}
                  aria-pressed={!mine}
                  onClick={() => setMine(false)}
                >
                  All PRs <span className="chip-count">{pulls.length}</span>
                </button>
                <button
                  className={"filter-chip" + (mine ? " active" : "")}
                  aria-pressed={mine}
                  onClick={() => setMine(true)}
                >
                  My PRs <span className="chip-count">{mineCount}</span>
                </button>
              </div>
              <div className="repo-picker">
                <button
                  className="repo-picker-btn"
                  title={repo}
                  aria-expanded={picker}
                  onClick={() => setPicker(!picker)}
                >
                  <Folder size={14} />
                  <span>{repo}</span>
                  <ChevronDown size={12} />
                </button>
                {picker && (
                  <div className="repo-menu open">
                    <Repository root={root} roots={roots} repo={repo} select={load} />
                  </div>
                )}
              </div>
            </>
          )}
        </div>
        <div className="topbar-right">
          <span className="github-pill">
            <GitPullRequest size={11} />
            GitHub CLI
          </span>
          {repo && (
            <>
              <button
                className="icon-btn"
                title="Refresh pull requests"
                disabled={loading}
                onClick={() => load(repo)}
              >
                <RefreshCw size={14} />
              </button>
              <button
                className="icon-btn"
                title="Toggle PR details"
                aria-pressed={details}
                onClick={() => inspect(!details)}
              >
                <PanelRight size={16} />
              </button>
            </>
          )}
        </div>
      </header>
      {!repo ? (
        <div className="surface-card connect">
          <h2 className="detail-title">Choose a GitHub repository</h2>
          <Repository root={root} roots={roots} repo={repo} select={load} />
        </div>
      ) : (
        <div className="pr-split">
          <div className="list-pane" ref={list}>
            <div className="search-bar-wrap">
              <div className="search-input-box">
                <Search size={13} />
                <input
                  autoFocus
                  className="search-input"
                  aria-label="Search pull requests"
                  placeholder="Search title, #number, branch, or thread…"
                  value={query}
                  onChange={(e) => search(e.target.value)}
                />
                {query && (
                  <button
                    className="search-clear visible"
                    title="Clear search"
                    onClick={() => search("")}
                  >
                    <X size={14} />
                  </button>
                )}
              </div>
            </div>
            <div className="pr-list-scroll" aria-label="Pull request list" role="region">
              {sections.map(
                ({ name, items }) =>
                  items.length > 0 && (
                    <section className="pr-group" key={name}>
                      <div className="pr-group-header">
                        <span>{name}</span>
                        <span>{items.length}</span>
                      </div>
                      {items.map((p) => (
                        <div
                          className={"pr-row" + (p === current ? " selected" : "")}
                          key={p.number}
                          onContextMenu={(e) => {
                            e.preventDefault();
                            setMenu({
                              number: p.number,
                              x: Math.max(4, Math.min(e.clientX, innerWidth - 170)),
                              y: Math.max(4, Math.min(e.clientY, innerHeight - 109)),
                            });
                          }}
                        >
                          <button
                            className="pr-select"
                            aria-pressed={p === current}
                            aria-label={"#" + p.number + " " + p.title}
                            onClick={(event) => {
                              choose(p);
                              event.currentTarget.focus({ preventScroll: true });
                            }}
                          >
                            <span className="pr-row-top">
                              <span className="pr-row-title-wrap">
                                <GitPullRequest
                                  className={p.state === "OPEN" && !p.isDraft ? "stat-add" : ""}
                                  size={12}
                                />
                                <span className="pr-num">#{p.number}</span>
                                <span className="pr-title" title={p.title}>
                                  {p.title}
                                </span>
                              </span>
                              <span className="pr-age">{elapsed(Date.parse(p.updatedAt))}</span>
                            </span>
                            <span className="pr-row-meta">
                              <span className="pr-meta-left">
                                <span>{repo.split("/")[1]}</span> ·{" "}
                                <span>@{p.author?.login ?? "ghost"}</span> ·{" "}
                                <span className="row-mono" title={p.headRefName}>
                                  {p.headRefName}
                                </span>
                              </span>
                              <Stats added={p.additions} removed={p.deletions} />
                            </span>
                            <span className="pr-row-bottom">
                              <span className="pr-blockers">
                                <Blockers pull={p} />
                              </span>
                            </span>
                          </button>
                          <button
                            className="add-to-chat-btn"
                            disabled={disabled}
                            aria-label={"Add #" + p.number + " to chat"}
                            onClick={() => add(url(p.number))}
                          >
                            <Plus size={11} />
                            Add to Chat
                          </button>
                        </div>
                      ))}
                    </section>
                  ),
              )}
              {loading ? (
                <div className="empty-state" role="status">
                  Loading pull requests…
                </div>
              ) : error ? (
                <div className="empty-state" role="alert">
                  {error}
                  <button className="btn-ghost" onClick={() => refresh((x) => x + 1)}>
                    Retry
                  </button>
                </div>
              ) : (
                <>
                  {!current && (
                    <div className="empty-state">
                      {filter
                        ? "No pull requests match"
                        : mine
                          ? "No pull requests for you"
                          : "No pull requests yet"}
                      {filter ? (
                        <button className="btn-ghost" onClick={() => search("")}>
                          Clear Search
                        </button>
                      ) : (
                        mine && (
                          <button className="btn-ghost" onClick={() => setMine(false)}>
                            Show All PRs
                          </button>
                        )
                      )}
                    </div>
                  )}
                  {next && (
                    <button className="btn-ghost load-more" onClick={() => setPage(next)}>
                      Show more
                    </button>
                  )}
                </>
              )}
            </div>
          </div>
          {details && current && (
            <PullDetail
              key={`${repo}#${current.number}@${current.oid ?? ""}`}
              repo={repo}
              pull={current}
              disabled={disabled}
              addToChat={add}
              open={() => void open(current.number)}
            />
          )}
        </div>
      )}
      {menu && (
        <div
          className="pr-context"
          role="menu"
          aria-label="Pull request actions"
          ref={menuRef}
          style={{ top: menu.y, left: menu.x }}
        >
          <button className="repo-option" role="menuitem" onClick={() => void copy(menu.number)}>
            <Copy size={13} />
            Copy URL
          </button>
          <button className="repo-option" role="menuitem" onClick={() => void open(menu.number)}>
            <ArrowUpRight size={13} />
            Open on GitHub
          </button>
          <button
            className="repo-option"
            role="menuitem"
            disabled={disabled}
            onClick={() => add(url(menu.number))}
          >
            <Plus size={13} />
            Add to Chat
          </button>
        </div>
      )}
      {notice && (
        <div role="status" className="toast-banner visible">
          {notice}
        </div>
      )}
    </main>
  );
}
