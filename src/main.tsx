import { createRoot } from "react-dom/client";
import { createStores } from "@usespice/core";
import { StoresProvider } from "@usespice/react";
import { bridgeEdge } from "@usespice/rpc";
import { connectTauri } from "@usespice/transport-tauri";
import { open } from "@tauri-apps/plugin-dialog";
import { agents } from "@/edges/agents";
import { agentStore, type Ports } from "@/features/agents/store";
import { App } from "@/app/App";
import "@fontsource/inter/latin-400.css";
import "@fontsource/inter/latin-600.css";
import "@fontsource/inter/latin-500.css";
import "@fontsource/geist-mono/latin-400.css";
import "@/agents.css";
import "@/app/app.css";
import "@/app/workspace.css";

const root = createRoot(document.getElementById("root")!);
const previewNotice = "Web preview only. Launch the desktop app with bun run dev.";

function webPorts(): Ports {
  const unavailable = () => Promise.reject(new Error(previewNotice));
  return {
    client: bridgeEdge(agents, { invoke: unavailable, on: () => () => {} }),
    folder: unavailable,
    files: unavailable,
  };
}

async function boot() {
  const desktop = "__TAURI_INTERNALS__" in window;
  const ports: Ports = desktop
    ? {
        client: bridgeEdge(agents, await connectTauri()),
        folder: () => open({ directory: true, title: "Choose a project for Tex" }),
        files: (defaultPath) =>
          open({ multiple: true, defaultPath, title: "Attach project files" }),
      }
    : webPorts();
  const stores = createStores([agentStore], ports);
  root.render(
    <StoresProvider stores={stores}>
      <App previewNotice={desktop ? undefined : previewNotice} />
    </StoresProvider>,
  );
}
void boot().catch((error: unknown) =>
  root.render(
    <p className="empty">
      Could not connect to Tex. Launch the desktop app with <code>bun run dev</code>.{" "}
      {String(error)}
    </p>,
  ),
);
