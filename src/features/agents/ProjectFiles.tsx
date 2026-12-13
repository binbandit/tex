import { useEffect, useMemo, useState } from "react";
import { useStoreHandle } from "@usespice/react";
import {
  Check,
  ChevronRight,
  File,
  Folder,
  FolderOpen,
  Plus,
  RefreshCw,
  Search,
} from "lucide-react";
import { agentStore } from "@/features/agents/store";
import { basename } from "@/features/agents/Sidebar";
import type { ProjectFiles } from "@/edges/agents";

export function useProjectFiles(root: string) {
  const actions = useStoreHandle(agentStore);
  const [revision, refresh] = useState(0);
  const [result, setResult] = useState<{ root: string; data?: ProjectFiles; error?: string }>();
  useEffect(() => {
    let cancelled = false;
    if (!root) return;
    setResult(undefined);
    void actions.projectFiles(root).then(
      (data) => {
        if (!cancelled) setResult({ root, data });
      },
      () => {
        if (!cancelled)
          setResult({
            root,
            error: "Could not list files. Check the project folder and try again.",
          });
      },
    );
    return () => {
      cancelled = true;
    };
  }, [root, actions, revision]);
  const current = result?.root === root ? result : undefined;
  return {
    paths: current?.data?.paths ?? [],
    truncated: current?.data?.truncated,
    error: current?.error,
    loading: !!root && !current,
    reload: () => refresh((x) => x + 1),
  };
}

export interface FileContext {
  root: string;
  choose: () => void;
  attach: (relativePath: string, skill?: boolean) => void;
  attached: string[];
  disabled: boolean;
}

interface ListProps {
  paths: string[];
  attached: string[];
  attach: FileContext["attach"];
  disabled: boolean;
  filter: boolean;
  prefix: string;
}
function groupPaths(paths: string[], prefix: string, filter: boolean) {
  const folders = new Map<string, string[]>();
  const files: string[] = [];
  for (const path of paths) {
    const end = filter ? -1 : path.indexOf("/", prefix.length);
    if (end === -1) files.push(path);
    else {
      const name = path.slice(0, end);
      const children = folders.get(name);
      if (children) children.push(path);
      else folders.set(name, [path]);
    }
  }
  return { folders, entries: [...folders.keys(), ...files] };
}

function Directory({ paths, prefix, attached, attach, disabled, filter }: ListProps) {
  const [open, expand] = useState<Set<string>>(() => new Set());
  const [limit, increase] = useState(100);
  const { folders, entries } = useMemo(
    () => groupPaths(paths, prefix, filter),
    [paths, prefix, filter],
  );
  return (
    <div className="directory">
      {entries.slice(0, limit).map((path) => {
        const children = folders.get(path);
        const expanded = open.has(path);
        if (children)
          return (
            <div key={path}>
              <button
                className="nav-row file-folder"
                aria-expanded={expanded}
                onClick={() => {
                  const next = new Set(open);
                  if (!next.delete(path)) next.add(path);
                  expand(next);
                }}
              >
                <ChevronRight size={12} />
                {expanded ? <FolderOpen size={15} /> : <Folder size={15} />}
                <span className="thread-title">{basename(path)}</span>
              </button>
              {expanded && (
                <Directory
                  paths={children}
                  prefix={path + "/"}
                  attached={attached}
                  attach={attach}
                  disabled={disabled}
                  filter={false}
                />
              )}
            </div>
          );
        const added = attached.includes(path);
        return (
          <button
            key={path}
            className="nav-row file-context"
            aria-label={(added ? "Attached " : "Attach ") + path}
            title={path}
            disabled={added || disabled}
            onClick={() => attach(path)}
          >
            <File size={14} />
            <span className="thread-title">{filter ? path : basename(path)}</span>
            {added ? <Check size={14} /> : <Plus size={14} />}
          </button>
        );
      })}
      {entries.length > limit && (
        <button className="nav-row" onClick={() => increase(limit + 100)}>
          Show more
        </button>
      )}
    </div>
  );
}

export function FileBrowser({ root, choose, attach, attached, disabled }: FileContext) {
  const { paths, loading, error, truncated, reload } = useProjectFiles(root);
  const [search, setSearch] = useState("");
  const query = search.toLowerCase().trim();
  const matches = useMemo(
    () => (query ? paths.filter((p) => p.toLowerCase().includes(query)) : paths),
    [paths, query],
  );
  if (!root)
    return (
      <div className="panel-empty">
        <FolderOpen size={20} />
        Choose a project to browse its files.
        <button className="setting-button" onClick={choose}>
          Open project
        </button>
      </div>
    );
  return (
    <>
      <div className="file-search">
        <label className="field-search">
          <Search size={14} />
          <input
            type="search"
            aria-label="Find project files"
            placeholder="Search files"
            spellCheck={false}
            autoComplete="off"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
        </label>
        <button className="icon-btn" title="Refresh files" disabled={loading} onClick={reload}>
          <RefreshCw size={14} />
        </button>
      </div>
      <div className="file-browser">
        <div className="section-header" title={root}>
          <span className="thread-title">{basename(root)}</span>
        </div>
        {loading ? (
          <div className="usage">Loading files…</div>
        ) : error ? (
          <p className="usage" role="alert">
            {error}
          </p>
        ) : !matches.length ? (
          <div className="usage">{query ? "No matching files" : "No project files"}</div>
        ) : (
          <Directory
            paths={matches}
            prefix=""
            attached={attached.map((p) => p.slice(root.length + 1))}
            attach={attach}
            disabled={disabled}
            filter={!!query}
            key={query}
          />
        )}
        {truncated && (
          <div className="usage">
            Project list truncated. Use the composer’s plus button for more files.
          </div>
        )}
      </div>
      <div className="file-hint">
        {disabled
          ? "File attachments are unavailable for this chat."
          : "Select a file to add its path to the draft."}
      </div>
    </>
  );
}
