import { useState } from "react";
import { useStoreHandle, useStoreValue } from "@usespice/react";
import { agentStore } from "@/features/agents/store";
import type { Gateway } from "@/edges/agents";

const portkeyUrl = "https://api.portkey.ai/v1";
const openrouterUrl = "https://openrouter.ai/api/v1";
export const gatewayName = (gateway: Gateway) =>
  gateway.portkey ? "Portkey" : gateway.url === openrouterUrl ? "OpenRouter" : "Gateway";

export function GatewayForm({ gateway, close }: { gateway: Gateway | null; close: () => void }) {
  const actions = useStoreHandle(agentStore);
  const failure = useStoreValue(actions.failure);
  const [url, setUrl] = useState(gateway?.url ?? portkeyUrl);
  const [kind, setKind] = useState(gateway ? gatewayName(gateway) : "Portkey");
  const portkey = kind === "Portkey";
  const openrouter = kind === "OpenRouter";
  const [key, setKey] = useState("");
  const [models, setModels] = useState(gateway?.models.join("\n") ?? "");
  const [pending, setPending] = useState(false);
  const [forget, setForget] = useState(false);
  const input = {
    id: gateway?.id ?? "",
    url: url.trim(),
    key: key.trim(),
    portkey,
    models: [
      ...new Set(
        models
          .split("\n")
          .map((m) => m.trim())
          .filter(Boolean),
      ),
    ],
  };
  async function discover() {
    setPending(true);
    const ids = await actions.discover(input);
    if (ids?.length) setModels([...new Set([...input.models, ...ids])].join("\n"));
    else if (ids) actions.failure.set("No models returned. Enter your deployment IDs below.");
    setPending(false);
  }
  return (
    <form
      className="gateway"
      autoComplete="off"
      onSubmit={async (e) => {
        e.preventDefault();
        setPending(true);
        if ((await actions.configure(input)) !== undefined) close();
        setPending(false);
      }}
    >
      <p>
        Use your company’s model gateway directly. Only send work to an endpoint you trust. Your
        gateway may log requests.
      </p>
      <label>
        Gateway type
        <select
          value={kind}
          disabled={!!gateway || pending}
          onChange={(e) => {
            const next = e.target.value;
            setKind(next);
            setKey("");
            setModels(next === "OpenRouter" ? "openai/gpt-4.1-mini" : "");
            setUrl(next === "Portkey" ? portkeyUrl : next === "OpenRouter" ? openrouterUrl : "");
            actions.failure.set("");
          }}
        >
          <option>Portkey</option>
          <option>OpenRouter</option>
          <option value="Gateway">OpenAI compatible</option>
        </select>
      </label>
      <label>
        API base URL
        <input
          required
          type="url"
          value={url}
          readOnly={!!gateway || openrouter}
          disabled={pending}
          placeholder="https://gateway.example.com/v1"
          spellCheck={false}
          onChange={(e) => {
            setKey("");
            setUrl(e.target.value);
          }}
        />
      </label>
      {openrouter && (
        <p>
          Tex requests zero data retention and excludes data collection. Your OpenRouter account’s
          safety retention settings apply.
        </p>
      )}
      <label>
        API key
        <input
          required
          type="password"
          disabled={pending}
          value={key}
          autoComplete="off"
          placeholder={gateway ? "Re-enter to save changes" : "Saved in macOS Keychain"}
          onChange={(e) => setKey(e.target.value)}
        />
      </label>
      <label>
        Model IDs, one per line
        <textarea
          rows={4}
          disabled={pending}
          spellCheck={false}
          required
          placeholder={
            openrouter ? "openai/gpt-4.1-mini" : "@bedrock/team-model\n@azure/team-deployment"
          }
          value={models}
          onChange={(e) => setModels(e.target.value)}
        />
      </label>
      <button
        className="control-pill"
        type="button"
        disabled={pending || !input.url || !input.key}
        onClick={discover}
      >
        Load models from gateway
      </button>
      {gateway && <p>Removing this connection disconnects its tasks. You can still read them.</p>}
      {failure && (
        <p className="status-failed" role="alert">
          {failure}
        </p>
      )}
      <div className="msg-header">
        {gateway && (
          <button
            className="btn-reject"
            type="button"
            disabled={pending}
            onClick={async () => {
              if (!forget) {
                setForget(true);
                return;
              }
              if ((await actions.forgetGateway(gateway.id)) !== undefined) close();
            }}
          >
            {forget ? "Confirm removal" : "Remove gateway"}
          </button>
        )}
        <button disabled={pending} className="btn-approve">
          Save gateway
        </button>
      </div>
    </form>
  );
}
