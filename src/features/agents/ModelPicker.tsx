import { useEffect, useState } from "react";
import { ChevronDown } from "lucide-react";
import type { Agent, Gateway, Snapshot } from "@/edges/agents";
import { menuEvents } from "@/features/agents/menu";
import { gatewayName } from "@/features/agents/GatewayForm";
import { modelName } from "@/features/agents/modelName";

export const names = {
  codex: "Codex",
  claude: "Claude Code",
  gemini: "Gemini CLI",
  antigravity: "Antigravity",
  gateway: "Gateway",
};
export interface Choice {
  agent: Agent;
  model: string;
  gateway: string;
}
interface Props extends Pick<Snapshot, "agents" | "gateways"> {
  choice: Choice;
  busy: boolean;
  locked: boolean;
  setModel: (model: string) => void;
  pick: (agent: Agent, gateway?: Gateway, model?: string) => void;
  add: () => void;
  open: boolean;
  toggle: () => void;
}
export function ModelPicker({
  agents,
  gateways,
  choice,
  busy,
  locked,
  pick,
  setModel,
  add,
  open,
  toggle,
}: Props) {
  const [filter, setFilter] = useState("");
  useEffect(() => {
    if (!open) setFilter("");
  }, [open]);
  const gateway = gateways.find((g) => g.id === choice.gateway);
  const query = filter.trim().toLowerCase();
  const visibleAgents = agents.filter((a) => names[a.agent].toLowerCase().includes(query));
  const groups = gateways
    .map((g) => ({
      gateway: g,
      models: g.models.filter((model) =>
        [gatewayName(g), model, modelName(model, g)].join(" ").toLowerCase().includes(query),
      ),
    }))
    .filter((g) => g.models.length);
  const label =
    (gateway ? gatewayName(gateway) : names[choice.agent]) +
    (choice.model ? " · " + modelName(choice.model, gateway) : "");
  return (
    <div className="menu">
      <button
        type="button"
        className="model-picker-btn"
        title={label}
        disabled={busy}
        aria-label="Agent and model"
        aria-expanded={open}
        onClick={toggle}
      >
        <span className="thread-title">{label}</span>
        <ChevronDown size={13} />
      </button>
      {open && (
        <div className="model-menu model-search open" {...menuEvents}>
          {!locked && (
            <input
              type="search"
              aria-label="Search models"
              placeholder="Search models"
              autoFocus
              autoComplete="off"
              value={filter}
              spellCheck={false}
              onChange={(e) => setFilter(e.target.value)}
            />
          )}
          <div className="model-results">
            {!visibleAgents.length && !groups.length && (
              <div className="usage">No models found</div>
            )}
            {locked && choice.agent === "gateway" && <div className="usage">{label}</div>}
            {visibleAgents
              .filter((a) => !locked || choice.agent === a.agent)
              .map((a) => (
                <button
                  type="button"
                  key={a.agent}
                  disabled={!a.path || locked}
                  onClick={() => pick(a.agent)}
                  className={"model-option" + (choice.agent === a.agent ? " selected" : "")}
                >
                  {names[a.agent]}
                  {!a.path && " · Not found"}
                </button>
              ))}
            {!locked && (
              <>
                {groups.map(({ gateway: g, models }) => (
                  <div key={g.id}>
                    <div className="usage">{g.url}</div>
                    {models.map((m) => (
                      <button
                        type="button"
                        key={m}
                        title={g.url + " · " + m}
                        className={
                          "model-option" +
                          (choice.gateway === g.id && choice.model === m ? " selected" : "")
                        }
                        onClick={() => pick("gateway", g, m)}
                      >
                        {gatewayName(g)} · {modelName(m, g)}
                      </button>
                    ))}
                  </div>
                ))}
              </>
            )}
          </div>
          {!locked && (
            <button
              type="button"
              className="model-option"
              disabled={!!query}
              hidden={!!query}
              onClick={add}
            >
              Add gateway…
            </button>
          )}
          {choice.agent !== "gateway" && !query && (
            <label className="model">
              Model override
              <input
                autoFocus={locked}
                value={choice.model}
                placeholder="CLI default"
                spellCheck={false}
                onChange={(e) => setModel(e.target.value.trim())}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    toggle();
                  }
                }}
              />
            </label>
          )}
          {locked && <div className="usage">Start a new chat to switch agents.</div>}
        </div>
      )}
    </div>
  );
}
