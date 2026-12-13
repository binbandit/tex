import { useLayoutEffect, useImperativeHandle, useRef, useState, type Ref } from "react";
import { Package, File, FolderOpen, Sparkles, ListChecks } from "lucide-react";
import { useProjectFiles } from "@/features/agents/ProjectFiles";

export function promptTrigger(text: string) {
  const match = /(?:^|\s)([@/])([^\s]*)$/.exec(text);
  const kind = match?.[1];
  if (!match || (kind !== "@" && kind !== "/")) return;
  const query = match[2] ?? "";
  return { kind, query, prefix: text.slice(0, -query.length - 1) } as const;
}

export interface SuggestionKeys {
  handle: (key: string) => boolean;
}
export interface PluginSuggestion {
  label: string;
  run: () => void;
}
interface Props {
  plugins: PluginSuggestion[];
  ref: Ref<SuggestionKeys>;
  kind: "@" | "/";
  query: string;
  project: string;
  choose: () => void;
  attach: (file: string, skill: boolean) => void;
  plan?: () => void;
}

export function PromptSuggestions({
  plugins,
  ref,
  kind,
  query,
  project,
  choose,
  attach,
  plan,
}: Props) {
  const skills = kind === "/";
  const { paths, loading, error } = useProjectFiles(project);
  const [cursor, move] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    move(0);
    if (list.current) list.current.scrollTop = 0;
  }, [query, kind]);
  const search = query.toLowerCase();
  const browse = {
    label: skills ? "Attach project skill" : "Attach project files",
    icon: FolderOpen,
    run: choose,
  };
  const items = search ? [] : [browse];
  if (skills && plan && "plan new idea".includes(search))
    items.push({ label: "Plan New Idea", icon: ListChecks, run: plan });
  if (skills) {
    const matches = plugins.filter((option) => option.label.toLowerCase().includes(search));
    const exact = (label: string) => label === "/" + search || label.endsWith(":" + search);
    matches.sort(
      (a, b) => Number(exact(b.label.toLowerCase())) - Number(exact(a.label.toLowerCase())),
    );
    for (const option of matches.slice(0, 10 - items.length)) {
      items.push({ ...option, icon: Package });
    }
  }
  for (const path of paths) {
    if (skills && !/(^|\/)SKILL\.md$/.test(path)) continue;
    if (!path.toLowerCase().includes(search)) continue;
    items.push({ label: path, icon: skills ? Sparkles : File, run: () => attach(path, skills) });
    if (items.length >= 12) break;
  }
  if (search) items.push(browse);
  const selected = Math.min(cursor, items.length - 1);
  useImperativeHandle(ref, () => ({
    handle(key) {
      if (key === "Enter" || key === "Tab") {
        items[selected]?.run();
        return true;
      }
      if (key !== "ArrowDown" && key !== "ArrowUp") return false;
      const next = (selected + (key === "ArrowUp" ? -1 : 1) + items.length) % items.length;
      move(next);
      list.current?.querySelectorAll("button")[next]?.scrollIntoView({ block: "nearest" });
      return true;
    },
  }));
  return (
    <div
      className="menu model-menu open prompt-suggestions"
      ref={list}
      aria-label={skills ? "Project skills" : "Project files"}
    >
      {items.map(({ label, icon: Icon, run }, i) => (
        <button
          key={i + label}
          type="button"
          className={"model-option" + (selected === i ? " selected" : "")}
          title={label}
          onMouseMove={() => move(i)}
          onMouseDown={(e) => e.preventDefault()}
          onClick={run}
        >
          <Icon size={14} />
          <span className="thread-title">{label}</span>
          {selected === i && <span>↵</span>}
        </button>
      ))}
      {(loading || error) && <div className="usage">{error ?? "Loading…"}</div>}
    </div>
  );
}
