import { useLayoutEffect, useRef, useState } from "react";
import { ArrowDown, ArrowUp, Search, X } from "lucide-react";

function findText(root: Element, query: string) {
  const ranges: Range[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const pattern = new RegExp(query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "gi");
  // A phrase can cross inline markup, including the sign and text of a diff line.
  const blocks = new Map<Element, Text[]>();
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (
      !(node instanceof Text) ||
      !node.length ||
      node.parentElement?.closest("button, .msg-agent-meta, details:not([open]) pre")
    )
      continue;
    const block =
      node.parentElement?.closest("p,li,td,th,h1,h2,h3,h4,h5,h6,pre,div,summary") ?? root;
    const group = blocks.get(block);
    if (group) group.push(node);
    else blocks.set(block, [node]);
  }
  for (const nodes of blocks.values()) {
    const text = nodes.map((node) => node.data).join("");
    let offset = 0,
      index = 0;
    function position(at: number) {
      let node = nodes[index];
      while (node && offset + node.length <= at) {
        offset += node.length;
        node = nodes[++index];
      }
      return { node, offset: at - offset };
    }
    for (const match of text.matchAll(pattern)) {
      const start = position(match.index);
      const last = position(match.index + match[0].length - 1);
      if (!start.node || !last.node) continue;
      const range = new Range();
      range.setStart(start.node, start.offset);
      range.setEnd(last.node, last.offset + 1);
      ranges.push(range);
      if (ranges.length === 1000) return ranges;
    }
  }
  return ranges;
}

export function FindBar({ scope, close }: { scope: "chat" | "changes"; close: () => void }) {
  const [query, search] = useState("");
  const [ranges, setRanges] = useState<Range[]>([]);
  const [index, select] = useState(0);
  const bar = useRef<HTMLDivElement>(null);
  const current = Math.min(index, ranges.length - 1);
  useLayoutEffect(() => {
    const container = bar.current?.parentElement;
    const root = container?.querySelector(
      scope === "chat" ? ".conversation-scroll" : ".changes-panel",
    );
    if (!query || !root) {
      setRanges([]);
      return;
    }
    const update = () => {
      const target = scope === "chat" ? root : root.querySelector(".diff-viewer");
      const matches = target ? findText(target, query) : [];
      setRanges(matches);
      if (CSS.highlights) CSS.highlights.set("found", new Highlight(...matches));
    };
    update();
    const observer = new MutationObserver(update);
    observer.observe(root, { childList: true, characterData: true, subtree: true });
    return () => {
      observer.disconnect();
      CSS.highlights?.delete("found");
    };
  }, [query, scope]);
  useLayoutEffect(() => {
    const active = ranges[current];
    if (!active) return;
    if (CSS.highlights) CSS.highlights.set("current-match", new Highlight(active));
    const pane = active.startContainer.parentElement?.closest(".conversation-scroll,.diff-viewer");
    if (pane) {
      const box = pane.getBoundingClientRect();
      const match = active.getBoundingClientRect();
      if (match.top < box.top || match.bottom > box.bottom)
        pane.scrollTop += match.top - box.top - box.height / 2;
      if (match.left < box.left || match.right > box.right)
        pane.scrollLeft += match.left - box.left - box.width / 2;
    }
    return () => {
      CSS.highlights?.delete("current-match");
    };
  }, [current, ranges]);
  function move(step: number) {
    if (ranges.length) select((current + step + ranges.length) % ranges.length);
  }
  const title = scope === "chat" ? "Find in Chat" : "Find in Changes";
  return (
    <div
      ref={bar}
      className="file-search find-bar"
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing) return;
        if (e.key === "Escape") {
          e.preventDefault();
          close();
        }
        if (e.key === "Enter" && e.target instanceof HTMLInputElement) {
          e.preventDefault();
          move(e.shiftKey ? -1 : 1);
        }
      }}
    >
      <label className="field-search">
        <Search size={14} />
        <input
          autoFocus
          placeholder={title}
          aria-label={title}
          value={query}
          spellCheck={false}
          autoComplete="off"
          onChange={(e) => {
            search(e.target.value);
            select(0);
          }}
        />
        {!!query && (
          <span className="muted" role="status">
            {current + 1} of {ranges.length}
            {ranges.length === 1000 ? "+" : ""}
          </span>
        )}
      </label>
      <button
        className="icon-btn"
        title="Previous match"
        onClick={() => move(-1)}
        disabled={!ranges.length}
      >
        <ArrowUp size={14} />
      </button>
      <button
        className="icon-btn"
        title="Next match"
        onClick={() => move(1)}
        disabled={!ranges.length}
      >
        <ArrowDown size={14} />
      </button>
      <button className="icon-btn" title="Close find" onClick={close}>
        <X size={14} />
      </button>
    </div>
  );
}
