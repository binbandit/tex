import { useLayoutEffect, useRef, useState } from "react";
import type { Task } from "@/edges/agents";
import { basename } from "@/features/agents/Sidebar";
import { elapsed } from "@/features/agents/Timeline";

interface Props {
  items: Task[];
  initial: number;
  select: (task: Task) => void;
  close: () => void;
}

export function RecentChats({ items, initial, select, close }: Props) {
  const [index, move] = useState(initial);
  const dialog = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    dialog.current?.showModal();
  }, []);
  useLayoutEffect(() => {
    dialog.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
    const release = (e: KeyboardEvent) => {
      if ((e.key === "Control" || e.key === "Meta") && !e.ctrlKey && !e.metaKey) {
        const task = items[index];
        if (task) select(task);
      }
    };
    window.addEventListener("keyup", release);
    window.addEventListener("blur", close);
    return () => {
      window.removeEventListener("keyup", release);
      window.removeEventListener("blur", close);
    };
  }, [close, items, index, select]);
  return (
    <dialog
      className="palette recent-chats"
      ref={dialog}
      aria-label="Recent chats"
      onCancel={close}
      onMouseDown={(e) => {
        if (e.target === dialog.current) close();
      }}
      onKeyDown={(e) => {
        if (e.key === "Tab" && (e.ctrlKey || e.metaKey)) {
          e.preventDefault();
          move((i) => (i + items.length + (e.shiftKey ? -1 : 1)) % items.length);
        } else if (e.key === "Enter") {
          e.preventDefault();
          const task = items[index];
          if (task) select(task);
        }
      }}
    >
      <div className="search-results" role="listbox" aria-label="Recent chats" tabIndex={-1}>
        {items.map((task, i) => (
          <button
            key={task.id}
            role="option"
            aria-selected={index === i}
            className="thread-row"
            onClick={() => select(task)}
          >
            <span className="thread-dot" />
            <span className="thread-title">{task.title}</span>
            <span className="thread-age">
              {basename(task.root)} · {elapsed(task.updated)}
            </span>
          </button>
        ))}
      </div>
    </dialog>
  );
}
