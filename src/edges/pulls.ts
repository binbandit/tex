import {
  rpcArray,
  rpcLiteral,
  rpcMethod,
  rpcNullableMethod,
  rpcNumber,
  rpcObject,
  rpcString,
  rpcUnion,
  type ArgsOf,
} from "@usespice/rpc";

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
    isOutdated: boolean;
    path: string;
    line: number | null;
    diffSide: "LEFT" | "RIGHT";
    comments: Connection<Comment & { url: string }>;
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
const submitPullReview = rpcNullableMethod<never>().args({
  ...pull,
  head: rpcString(),
  decision: rpcUnion(rpcLiteral("COMMENT"), rpcLiteral("APPROVE"), rpcLiteral("REQUEST_CHANGES")),
  body: rpcString(),
  comments: rpcArray(
    rpcObject({
      path: rpcString(),
      line: rpcNumber(),
      side: rpcUnion(rpcLiteral("LEFT"), rpcLiteral("RIGHT")),
      body: rpcString(),
    }),
  ),
});
export type PullReviewRequest = ArgsOf<typeof submitPullReview>;
export type PullReviewComment = PullReviewRequest["comments"][number];
export type PullReviewThread = PullDetail["reviewThreads"]["nodes"][number];
export const pullMethods = {
  githubOrigin: rpcNullableMethod<string>().args({ root: rpcString() }),
  pulls: rpcMethod<PullPage>().args({ repo, cursor: rpcString() }),
  pullDetail: rpcMethod<PullDetail>().args(pull),
  pullFiles: rpcMethod<PullFile[]>().args({ ...pull, page: rpcNumber(), head: rpcString() }),
  openPull: rpcNullableMethod<never>().args(pull),
  submitPullReview,
};
