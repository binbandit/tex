import { useEffect, useId, useRef, useState } from "react";
import { ChevronDown, MessageSquare, X } from "lucide-react";
import {
  formatLocation,
  reviewDecisions,
  reviewTextLimit,
  type ReviewDraft,
} from "./PullReviewDraft";

type ReviewProps = {
  repo: string;
  number: number;
  head: string;
  unavailable: string;
  ownPull: boolean;
  draft: ReviewDraft;
  edit: (draft: ReviewDraft) => void;
  discard: () => void;
  submit: () => Promise<boolean>;
};

const decisions = ["COMMENT", "APPROVE", "REQUEST_CHANGES"] as const;

export function PullReview({
  repo,
  number,
  head,
  unavailable,
  ownPull,
  draft,
  edit,
  discard,
  submit,
}: ReviewProps) {
  const [open, setOpen] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const control = useRef<HTMLDivElement>(null);
  const discardDialog = useRef<HTMLDialogElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const focus = useRef<HTMLButtonElement>(null);
  const dialogId = useId();
  const summaryId = useId();
  const radioName = useId();
  const { decision, body, comments, editor, sending, error } = draft;
  const missingText =
    (decision === "COMMENT" && !body.trim() && !comments.length) ||
    (decision === "REQUEST_CHANGES" && !body.trim());
  const ready =
    !unavailable && !sending && !editor && !missingText && (!ownPull || decision === "COMMENT");

  function close() {
    setOpen(false);
    setConfirming(false);
  }

  useEffect(() => {
    if (!open) return;
    function outside(event: PointerEvent) {
      if (event.target instanceof Node && !control.current?.contains(event.target)) close();
    }
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [open]);

  useEffect(() => {
    if (open) focus.current?.focus();
  }, [open, confirming]);

  function closeAndFocus() {
    close();
    trigger.current?.focus();
  }

  return (
    <div
      className="review-control"
      ref={control}
      onKeyDown={(event) => {
        if (event.key === "Escape" && open && !discardDialog.current?.open) {
          event.preventDefault();
          event.stopPropagation();
          closeAndFocus();
        }
      }}
    >
      <button
        type="button"
        className={"btn-ghost" + (open ? " active" : "")}
        aria-label="Review pull request"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={open ? dialogId : undefined}
        disabled={!!unavailable}
        title={unavailable || undefined}
        ref={trigger}
        onClick={() => (open ? close() : setOpen(true))}
      >
        Review pull request
        {comments.length > 0 && <span className="review-trigger-count">{comments.length}</span>}
        <ChevronDown size={12} />
      </button>
      {open && (
        <section
          className="review-popover"
          role="dialog"
          id={dialogId}
          aria-label="Review pull request"
        >
          <div className="review-popover-header">
            <span className="review-popover-title">
              {confirming ? "Confirm review" : "Review pull request"}
            </span>
            <button
              type="button"
              className="icon-btn"
              aria-label="Close review popover"
              onClick={closeAndFocus}
              ref={confirming ? undefined : focus}
            >
              <X size={14} />
            </button>
          </div>
          <div className="review-popover-body">
            {confirming ? (
              <dl className="review-destination">
                <dt>Destination</dt>
                <dd>
                  https://github.com/{repo}/pull/{number}
                </dd>
                <dt>Review decision</dt>
                <dd>{reviewDecisions[decision]}</dd>
                <dt>Head commit</dt>
                <dd>
                  <code>{head}</code>
                </dd>
              </dl>
            ) : (
              <>
                <div>
                  <div className="review-field-label">Review decision</div>
                  <div className="decision-segment" role="radiogroup" aria-label="Review decision">
                    {decisions.map((value) => (
                      <label
                        key={value}
                        className="decision-btn"
                        data-decision={value}
                        title={
                          ownPull && value !== "COMMENT"
                            ? "Only other reviewers can select this decision."
                            : undefined
                        }
                      >
                        <input
                          type="radio"
                          name={radioName}
                          checked={decision === value}
                          disabled={sending || (ownPull && value !== "COMMENT")}
                          onChange={() => edit({ ...draft, decision: value })}
                        />
                        {reviewDecisions[value]}
                      </label>
                    ))}
                  </div>
                </div>
                <div>
                  <label className="review-field-label" htmlFor={summaryId}>
                    Summary
                  </label>
                  <textarea
                    className="review-summary-input"
                    id={summaryId}
                    placeholder="Leave a review summary…"
                    disabled={sending}
                    maxLength={reviewTextLimit}
                    value={body}
                    onChange={(event) => edit({ ...draft, body: event.target.value })}
                  />
                </div>
              </>
            )}
            {comments.length > 0 && (
              <div>
                <div className="review-inline-note">
                  <MessageSquare size={12} />
                  {comments.length} inline {comments.length === 1 ? "comment" : "comments"} on diff
                  lines
                </div>
                <ul className="review-comment-locations">
                  {comments.map((comment) => {
                    const location = formatLocation(comment);
                    return <li key={location}>{location}</li>;
                  })}
                </ul>
              </div>
            )}
            {editor && (
              <div className="review-inline-note">
                Save or cancel the inline comment to continue.
                <button
                  type="button"
                  className="thread-chat-btn"
                  onClick={() => edit({ ...draft, editor: undefined })}
                >
                  Cancel inline comment
                </button>
              </div>
            )}
            {error && (
              <div className="row-sub" role="alert">
                {error}
              </div>
            )}
          </div>
          <div className="review-popover-footer">
            {confirming ? (
              <>
                <button
                  type="button"
                  className="btn-ghost"
                  disabled={sending}
                  ref={focus}
                  onClick={() => setConfirming(false)}
                >
                  Back
                </button>
                <button
                  type="button"
                  className="btn-primary"
                  disabled={!ready}
                  onClick={async () => {
                    if (await submit()) closeAndFocus();
                    else setConfirming(false);
                  }}
                >
                  {sending ? "Sending…" : "Confirm and send"}
                </button>
              </>
            ) : (
              <>
                <button
                  type="button"
                  className="btn-discard"
                  disabled={sending}
                  onClick={() => discardDialog.current?.showModal()}
                >
                  Discard review
                </button>
                <button
                  type="button"
                  className="btn-primary"
                  disabled={!ready}
                  onClick={() => setConfirming(true)}
                >
                  Submit
                </button>
              </>
            )}
          </div>
          <dialog ref={discardDialog} aria-label="Discard review?">
            <div className="modal-body">
              <strong className="review-popover-title">Discard review?</strong>
              <p>
                {comments.length > 0
                  ? `${comments.length} pending ${comments.length === 1 ? "comment" : "comments"} will be deleted.`
                  : "Your draft review will be deleted."}
              </p>
              <div className="review-popover-footer">
                <button
                  type="button"
                  className="btn-ghost"
                  onClick={() => discardDialog.current?.close()}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  className="btn-primary discard-confirm"
                  onClick={() => {
                    discardDialog.current?.close();
                    discard();
                    closeAndFocus();
                  }}
                >
                  Discard review
                </button>
              </div>
            </div>
          </dialog>
        </section>
      )}
    </div>
  );
}
