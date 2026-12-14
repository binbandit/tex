import { useEffect, useRef, useState } from "react";
import { Globe, Laptop, Network, Plus, ShieldCheck, X } from "lucide-react";
import { names, type Choice } from "@/features/agents/ModelPicker";
import { gatewayName } from "@/features/agents/GatewayForm";
import { modelName } from "@/features/agents/modelName";
import type { Snapshot, Subagent, Plugin } from "@/edges/agents";
import "@/app/team.css";

interface Props extends Pick<Snapshot, "agents" | "gateways"> {
  parent: Choice;
  preset?: Plugin;
  plugins: Plugin[];
  errorMessage?: string;
  readOnly: boolean;
  initial: Subagent[];
  apply: (team: Subagent[]) => void;
  close: () => void;
}

function validate(roles: Subagent[]) {
  const seen = new Set<string>();
  const bytes = new TextEncoder();
  for (const role of roles) {
    const name = role.name.trim().toLowerCase();
    if (!name || !/^[\p{L}\p{N} ._-]+$/u.test(name))
      return "Give each role a short, descriptive name";
    if (seen.has(name)) return "Give each role a unique name";
    seen.add(name);
    if (/^-|\s/u.test(role.model) || bytes.encode(role.model).length > 180)
      return "Check the model ID";
    if (bytes.encode(role.instructions).length > 4000) return "Keep instructions under 4 KB";
  }
}

export default function Subagents({
  agents,
  gateways,
  plugins,
  preset,
  errorMessage,
  parent,
  readOnly,
  initial,
  apply,
  close,
}: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [team, setTeam] = useState(initial);
  useEffect(() => {
    dialog.current?.showModal();
  }, []);
  const routes: Choice[] = [
    ...agents.filter((a) => a.path).map(({ agent }) => ({ agent, model: "", gateway: "" })),
    ...gateways.flatMap((g) =>
      g.models.map((model) => ({ agent: "gateway" as const, model, gateway: g.id })),
    ),
  ];
  function indexOf(role: Choice) {
    return routes.findIndex(
      (r) =>
        role.agent === r.agent &&
        role.gateway === r.gateway &&
        (role.agent !== "gateway" || role.model === r.model),
    );
  }
  function label(route: Choice) {
    const gateway = gateways.find((g) => g.id === route.gateway);
    return [gateway ? gatewayName(gateway) : names[route.agent], modelName(route.model, gateway)]
      .filter(Boolean)
      .join(" · ");
  }
  function change(index: number, fields: Partial<Subagent>) {
    setTeam(team.map((role, i) => (i === index ? { ...role, ...fields } : role)));
  }
  const error =
    !routes.length && !team.length
      ? "Set up a CLI or gateway in Settings"
      : team.some((role) => indexOf(role) === -1)
        ? "Choose an available provider for each role"
        : validate(team);
  const roles = (preset ? [preset] : plugins).flatMap((p) =>
    p.components.filter((c) => c.kind === "agent").map((c) => ({ p, c })),
  );
  function add(template?: (typeof roles)[number]) {
    const route = routes[0];
    if (!route || team.length >= 4) return;
    setTeam([
      ...team,
      {
        ...route,
        name: template?.c.name ?? "",
        permission: "read",
        instructions: "",
        ...(template && { plugin: { id: template.p.id, path: template.c.path } }),
      },
    ]);
    requestAnimationFrame(() =>
      dialog.current?.querySelectorAll<HTMLInputElement>(".role-name-input")[team.length]?.focus(),
    );
  }
  return (
    <dialog className="subagents-dialog" aria-labelledby="team-title" ref={dialog} onCancel={close}>
      <div className="dialog-header">
        <div className="dialog-header-left">
          <Network size={16} />
          <h2 className="dialog-title" id="team-title">
            {preset ? preset.name + " defaults" : "Subagents"}
          </h2>
          <span className="dialog-count-pill">{team.length} / 4 roles</span>
        </div>
        <button type="button" className="icon-btn" aria-label="Close dialog" onClick={close}>
          <X size={15} />
        </button>
      </div>
      <div className="dialog-policy-bar">
        <div className="policy-parent">
          <span className="agent-dot" />
          <span>
            {preset ? (
              <>
                Choose the agents offered when you use <strong>{preset.name}</strong> in Tex.
              </>
            ) : (
              <>
                <strong>{label(parent)}</strong> can use these roles this turn.
              </>
            )}
          </span>
        </div>
        <span className="policy-tag">{readOnly ? "Read-only · " : ""}This Mac</span>
      </div>
      <div className="dialog-body">
        {team.map((role, index) => {
          const gateway = gateways.find((g) => g.id === role.gateway);
          const current = indexOf(role);
          const template = roles.find(
            ({ p, c }) => p.id === role.plugin?.id && c.path === role.plugin.path,
          );
          const restricted = readOnly || template?.c.readOnly;
          return (
            <div className="role-card" key={index}>
              <div className="role-row-top">
                <input
                  className="role-name-input"
                  aria-label="Subagent role name"
                  placeholder="Role name (e.g. Docs Reviewer)"
                  maxLength={48}
                  value={role.name}
                  onChange={(e) => change(index, { name: e.target.value })}
                />
                <select
                  className="role-select"
                  title={label(role)}
                  aria-label="Provider or CLI model"
                  value={current}
                  onChange={(e) => {
                    const route = routes[Number(e.target.value)];
                    if (route) change(index, route);
                  }}
                >
                  {current === -1 && (
                    <option value={-1} disabled>
                      Unavailable · {label(role)}
                    </option>
                  )}
                  {routes.map((route, i) => (
                    <option key={i} value={i}>
                      {label(route)}
                      {route.gateway &&
                        gateways.length > 1 &&
                        " · " + gateways.find((g) => g.id === route.gateway)?.url}
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  className="role-remove-btn"
                  aria-label="Remove role"
                  onClick={() => setTeam(team.filter((_, i) => i !== index))}
                >
                  <X size={14} />
                </button>
              </div>
              {role.plugin && (
                <span className="role-route-label">
                  {template ? template.p.name + " / " + template.c.name : "Plugin unavailable"}
                </span>
              )}
              <div className="role-row-mid">
                <div className="role-route-label">
                  {role.agent === "gateway" ? (
                    <>
                      <Globe size={12} />
                      <span title={gateway?.url}>{gateway?.url}</span>
                    </>
                  ) : (
                    <>
                      <Laptop size={12} />
                      <input
                        aria-label="CLI model ID"
                        placeholder="CLI model (default)"
                        maxLength={180}
                        value={role.model}
                        onChange={(e) => change(index, { model: e.target.value })}
                      />
                    </>
                  )}
                </div>
                <div className="perm-segment" role="group" aria-label="Permissions">
                  {(["read", "ask"] as const).map((permission) => {
                    const active = (restricted ? "read" : role.permission) === permission;
                    return (
                      <button
                        type="button"
                        key={permission}
                        className={"perm-btn" + (active ? " active" : "")}
                        disabled={permission === "ask" && restricted}
                        aria-pressed={active}
                        onClick={() => change(index, { permission })}
                      >
                        {permission === "read" ? "Read-only" : "Ask before edits"}
                      </button>
                    );
                  })}
                </div>
              </div>
              <textarea
                className="role-instructions"
                placeholder="Instructions for this subagent…"
                aria-label="Subagent instructions"
                rows={1}
                maxLength={4000}
                value={role.instructions}
                onChange={(e) => change(index, { instructions: e.target.value })}
              />
            </div>
          );
        })}
        <div className="add-role-row">
          {!preset && (
            <button
              type="button"
              className="btn-secondary"
              disabled={!routes.length || team.length >= 4}
              onClick={() => add()}
            >
              <Plus size={13} /> Add role
            </button>
          )}
          {!!roles.length && (
            <select
              className="role-select"
              aria-label="Add plugin role"
              value=""
              disabled={team.length >= 4 || !routes.length}
              onChange={(e) => {
                const t = roles[Number(e.target.value)];
                if (t) add(t);
              }}
            >
              <option value="" disabled>
                Add plugin role
              </option>
              {roles.map(({ p, c }, i) => (
                <option value={i} key={p.id + c.path}>
                  {p.name} · {c.name}
                </option>
              ))}
            </select>
          )}
          <span className="add-role-hint" aria-live="polite">
            {errorMessage ||
              error ||
              (team.length === 4 ? "Maximum of 4 roles reached" : "Up to 4 roles per turn")}
          </span>
        </div>
      </div>
      <div className="dialog-footer">
        <div className="footer-guardrail">
          <ShieldCheck size={14} />
          Tex asks before delegating and sharing results
        </div>
        <div className="footer-actions">
          <button type="button" className="btn-ghost" onClick={close}>
            Cancel
          </button>
          <button
            type="button"
            className="btn-primary"
            disabled={!!error && team.length > 0}
            onClick={() =>
              apply(
                team.map((role) => ({
                  ...role,
                  name: role.name.trim(),
                  permission: readOnly ? "read" : role.permission,
                })),
              )
            }
          >
            {preset ? "Save defaults" : "Apply"}
          </button>
        </div>
      </div>
    </dialog>
  );
}
