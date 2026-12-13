import { rpcMethod, rpcNullableMethod, rpcNumber, rpcString } from "@usespice/rpc";

type Author = { login: string } | null;
type Connection<T> = { nodes: T[]; totalCount: number };
type Comment = { author: Author; bodyText: string; createdAt: string };

export type Pull = {
  number: number;
  title: string;
  state: "OPEN" | "CLOSED" | "MERGED";
  isDraft: boolean;
  isInMergeQueue: boolean;
  viewerDidAuthor: boolean;
  updatedAt: string;
  additions: number;
  deletions: number;
  author: Author;
  headRefName: string;
  baseRefName: string;
  reviewDecision: "APPROVED" | "CHANGES_REQUESTED" | "REVIEW_REQUIRED" | null;
  mergeable: "MERGEABLE" | "CONFLICTING" | "UNKNOWN";
  checks: string | null;
  oid: string | null;
};

export type PullPage = {
  nodes: Pull[];
  pageInfo: { hasNextPage: boolean; endCursor: string | null };
};
export type PullDetail = {
  number: number;
  bodyText: string;
  changedFiles: number;
  headRefOid: string;
  comments: Connection<Comment>;
  reviews: Connection<Comment & { state: string }>;
  reviewThreads: Connection<{
    isResolved: boolean;
    path: string;
    line: number | null;
    comments: Connection<Comment>;
  }>;
  commits: Connection<{
    commit: {
      oid: string;
      messageHeadline: string;
      committedDate: string;
      author: { name: string | null } | null;
    };
  }>;
  checks: Connection<
    { name: string; status: string; conclusion: string | null } | { context: string; state: string }
  > | null;
};
export type PullFile = {
  path: string;
  previous: string | null;
  status: string;
  added: number;
  removed: number;
  patch: string | null;
};

const repo = rpcString();
const pull = { repo, number: rpcNumber() };
export const pullMethods = {
  githubOrigin: rpcNullableMethod<string>().args({ root: rpcString() }),
  pulls: rpcMethod<PullPage>().args({ repo, cursor: rpcString() }),
  pullDetail: rpcMethod<PullDetail>().args(pull),
  pullFiles: rpcMethod<PullFile[]>().args({ ...pull, page: rpcNumber() }),
  openPull: rpcNullableMethod<never>().args(pull),
};
