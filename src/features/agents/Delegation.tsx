import { Network } from "lucide-react";
import type { Entry } from "@/edges/agents";

type RecordItem = Extract<Entry, { kind: "tool" }>;
export function Delegation({ args, item }: { args: unknown; item?: RecordItem }) {
  if (
    typeof args !== "object" ||
    !args ||
    !("from" in args) ||
    typeof args.from !== "string" ||
    !("destination" in args) ||
    typeof args.destination !== "string"
  )
    return (
      <pre>
        {JSON.stringify(args, null, 2)}
        {item?.output}
      </pre>
    );
  const brief = "brief" in args && typeof args.brief === "string" ? args.brief : "";
  const result =
    item?.output ?? ("result" in args && typeof args.result === "string" ? args.result : "");
  const role = "role" in args && typeof args.role === "string" ? args.role : "Result";
  const access = "access" in args && typeof args.access === "string" ? args.access : "";
  const status = item
    ? item.failed
      ? "Failed"
      : "shared" in args
        ? args.shared
          ? "Returned"
          : "Withheld"
        : "Skipped"
    : "";
  return (
    <div className="delegation-card">
      <div className="delegation-header">
        <div className="delegation-dest">
          <Network size={14} />
          <span className="delegation-role">{role}</span>
          <span className="delegation-provider">
            <bdi>{args.from}</bdi> → <bdi>{args.destination}</bdi>
          </span>
        </div>
        <div className="delegation-badges">
          {access && <span className="state-pill">{access}</span>}
          {status && <span className="state-pill returned">{status}</span>}
        </div>
      </div>
      {brief && (
        <div className="delegation-section">
          <div className="delegation-label">Brief</div>
          <div className="delegation-text">{brief}</div>
          {!item && (
            <div className="delegation-note">
              Uses this workspace and the selected provider’s account. File changes are visible to
              the parent.
            </div>
          )}
        </div>
      )}
      {result && (
        <div className="delegation-section result-block">
          <div className="delegation-label">{item ? "Result" : "Result to share"}</div>
          <div className="delegation-text">{result}</div>
        </div>
      )}
    </div>
  );
}
