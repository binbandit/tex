import { Plus } from "lucide-react";
import type { PullReviewComment, PullReviewThread } from "@/edges/pulls";
import { elapsed } from "@/features/agents/Timeline";
import { formatLocation, reviewTextLimit, type ReviewLocation } from "./PullReviewDraft";

export function InlineReviewButton({
  location,
  existing,
  open,
}: {
  location: ReviewLocation;
  existing: boolean;
  open: () => void;
}) {
  const label = `${existing ? "Edit" : "Add"} inline comment on ${formatLocation(location)}`;
  return (
    <button
      type="button"
      className="diff-comment-trigger"
      aria-label={label}
      title={label}
      onClick={open}
    >
      <Plus size={13} />
    </button>
  );
}

export function InlineReviewDraft({
  editor,
  comment,
  sending,
  onEdit,
  onSave,
  onCancel,
  onRemove,
}: {
  editor?: PullReviewComment;
  comment?: PullReviewComment;
  sending?: boolean;
  onEdit: (text: string) => void;
  onSave: () => void;
  onCancel: () => void;
  onRemove: () => void;
}) {
  return (
    <div className="inline-thread-wrap">
      {editor ? (
        <form
          className="inline-composer-box"
          onSubmit={(event) => {
            event.preventDefault();
            if (editor.body.trim()) onSave();
          }}
        >
          <textarea
            autoFocus
            className="inline-composer-input"
            aria-label={`Inline comment on ${formatLocation(editor)}`}
            placeholder={`Leave an inline comment on line ${editor.line}…`}
            maxLength={reviewTextLimit}
            value={editor.body}
            onChange={(event) => onEdit(event.target.value)}
            onKeyDown={(event) => {
              if (event.nativeEvent.isComposing) return;
              if (event.key === "Escape") {
                event.preventDefault();
                onCancel();
              } else if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
                event.preventDefault();
                event.currentTarget.form?.requestSubmit();
              }
            }}
          />
          <div className="inline-composer-actions">
            <button type="button" className="btn-ghost" onClick={onCancel}>
              Cancel
            </button>
            <button className="btn-primary" disabled={!editor.body.trim()}>
              {comment ? "Save comment" : "Add comment"}
            </button>
          </div>
        </form>
      ) : (
        comment && (
          <div className="inline-comment-item">
            <div className="inline-comment-head">
              <span className="inline-comment-meta">Draft · {formatLocation(comment)}</span>
              <button
                type="button"
                className="thread-chat-btn"
                disabled={sending}
                onClick={onRemove}
              >
                Remove comment
              </button>
            </div>
            <div className="inline-comment-body">{comment.body}</div>
          </div>
        )
      )}
    </div>
  );
}

export function ReviewThread({
  thread,
  pullUrl,
  addToChat,
  disabled,
}: {
  thread: PullReviewThread;
  pullUrl: string;
  addToChat: (url: string) => void;
  disabled: boolean;
}) {
  const first = thread.comments.nodes[0];
  const anchor = first?.url?.match(/#discussion_r\d+$/)?.[0];
  const link =
    anchor && first?.url.slice(0, -anchor.length).toLowerCase() === pullUrl.toLowerCase()
      ? pullUrl + anchor
      : undefined;
  return (
    <div className="inline-thread-wrap">
      <div className="inline-comment-head">
        <span className="inline-comment-meta">
          {thread.path}
          {thread.line !== null && " L" + thread.line} ·{" "}
          {thread.isResolved ? "Resolved" : "Unresolved"}
        </span>
        {link && (
          <button
            type="button"
            className="thread-chat-btn"
            disabled={disabled}
            onClick={() => addToChat(link)}
          >
            <Plus size={11} /> Add to Chat
          </button>
        )}
      </div>
      {thread.comments.totalCount > thread.comments.nodes.length && (
        <span className="row-sub">Latest 10 comments</span>
      )}
      {thread.comments.nodes.map((comment) => (
        <div className="inline-comment-item" key={comment.url}>
          <span className="inline-comment-meta">
            @{comment.author?.login ?? "ghost"}
            <span className="inline-comment-age">{elapsed(Date.parse(comment.createdAt))}</span>
          </span>
          <div className="inline-comment-body">{comment.bodyText}</div>
        </div>
      ))}
    </div>
  );
}
