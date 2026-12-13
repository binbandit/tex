import type { Snapshot, Task } from "@/edges/agents";

export const groups = [
  { key: "attention", label: "Needs attention", filter: "Needs action" },
  { key: "failed", label: "Failed", filter: "Failed" },
  { key: "running", label: "Running", filter: "Running" },
] as const;
export type Group = (typeof groups)[number]["key"];
export const states = {
  approval: { label: "Approval", heading: "Approval required", group: "attention" },
  review: { label: "File review", heading: "File review requested", group: "attention" },
  failed: { label: "Failed", heading: "Run failed", group: "failed" },
  running: { label: "Running", heading: "Running in background", group: "running" },
} as const;
export interface InboxItem {
  task: Task;
  kind: keyof typeof states;
  count: number;
}
export function inboxItems(tasks: Task[], counts: Snapshot["reviewCounts"]) {
  const sections: Record<Group, InboxItem[]> = { attention: [], failed: [], running: [] };
  for (const task of tasks) {
    if (task.archived) continue;
    const count = counts[task.id] ?? 0;
    const kind =
      task.status === "stopped" ||
      task.status === "complete" ||
      (task.status === "failed" && task.failureSeen)
        ? count
          ? "review"
          : null
        : task.status;
    if (kind) sections[states[kind].group].push({ task, kind, count });
  }
  return sections;
}
