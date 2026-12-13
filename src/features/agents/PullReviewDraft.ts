import { useSyncExternalStore } from "react";
import type { PullReviewComment, PullReviewRequest } from "@/edges/pulls";

export type ReviewLocation = Omit<PullReviewComment, "body">;
export type ReviewDraft = Pick<PullReviewRequest, "decision" | "body" | "comments"> & {
  editor?: PullReviewComment;
  sending?: boolean;
  error?: string;
};

export const reviewDecisions = {
  COMMENT: "Comment",
  APPROVE: "Approve",
  REQUEST_CHANGES: "Request changes",
} satisfies Record<ReviewDraft["decision"], string>;

export const inlineLimit = 50;
export const reviewTextLimit = 65_536;

const empty: ReviewDraft = { decision: "COMMENT", body: "", comments: [] };
const drafts = new Map<string, ReviewDraft>();
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function readReviewDraft(key: string) {
  return drafts.get(key) ?? empty;
}

export function useReviewDraft(key: string) {
  return useSyncExternalStore(subscribe, () => readReviewDraft(key));
}

export function updateReviewDraft(key: string, draft?: ReviewDraft) {
  if (draft) drafts.set(key, draft);
  else drafts.delete(key);
  for (const listener of listeners) listener();
}

export function sameLocation(a: ReviewLocation, b: ReviewLocation) {
  return a.path === b.path && a.side === b.side && a.line === b.line;
}

export function formatLocation({ path, side, line }: ReviewLocation) {
  return `${path}:${line} (${side === "LEFT" ? "old" : "new"})`;
}
