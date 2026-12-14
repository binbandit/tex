import { useState, useRef, type ReactNode } from "react";
import { useStoreHandle, useStoreValue } from "@usespice/react";
import {
  ArrowLeft,
  Box,
  Contrast,
  Keyboard,
  Search,
  Send,
  Settings as Gear,
  ShieldCheck,
} from "lucide-react";
import type { Agent, Gateway, Preference } from "@/edges/agents";
import { agentStore } from "@/features/agents/store";
import { names } from "@/features/agents/ModelPicker";
import { gatewayName } from "@/features/agents/GatewayForm";
import { modelName } from "@/features/agents/modelName";
import { commands, shortcut } from "@/features/agents/shortcuts";
import brand from "@/tex.svg";

const sections = [
  { title: "General", icon: Gear },
  { title: "Appearance", icon: Contrast },
  { title: "Agents", icon: Send },
  { title: "Models", icon: Box },
  { title: "Privacy", icon: ShieldCheck },
  { title: "Keyboard shortcuts", icon: Keyboard },
] as const;
type Section = (typeof sections)[number]["title"];

export interface SettingsProps {
  defaults: Partial<Record<Agent, string>>;
  setDefault: (a: Agent, model: string) => void;
  openGateway: (g: Gateway | null) => void;
  close: () => void;
}

interface Row {
  title: string;
  description?: string;
  control?: ReactNode;
}
type Group = { label?: string; rows: Row[] };

export function Settings({
  initial,
  defaults,
  setDefault,
  openGateway,
  close,
}: SettingsProps & { initial: Section }) {
  const actions = useStoreHandle(agentStore);
  const { agents, gateways, preferences: settings } = useStoreValue(actions.value);
  const error = useStoreValue(actions.failure);
  const [section, select] = useState<Section>(initial);
  const [query, setQuery] = useState("");
  const searchInput = useRef<HTMLInputElement>(null);
  const [filter, setFilter] = useState("");
  const search = query.toLowerCase().trim();
  const modelQuery = filter.toLowerCase().trim();

  function toggle(name: Preference, title: string, description?: string): Row {
    const enabled = settings[name] ?? name === "wrapCode";
    return {
      title,
      description,
      control: (
        <button
          type="button"
          role="switch"
          className="toggle"
          aria-label={title}
          aria-checked={enabled}
          onClick={() => actions.setPreference(name, !enabled)}
        />
      ),
    };
  }
  function visit(title: Section) {
    setQuery("");
    select(title);
  }
  const connections: Row[] = gateways.map((g) => ({
    title: gatewayName(g),
    description: g.url,
    control: (
      <button
        aria-label={"Manage " + gatewayName(g) + " · " + g.url}
        className="setting-button"
        onClick={() => openGateway(g)}
      >
        Manage
      </button>
    ),
  }));
  const gateway: Row = {
    title: "Model gateways",
    description: "Connect Portkey, OpenRouter or a compatible endpoint.",
    control: (
      <button className="setting-button" onClick={() => openGateway(null)}>
        Add gateway
      </button>
    ),
  };
  const keys: Record<string, string> = {
    ...Object.fromEntries(commands.filter((c) => c.key).map((c) => [c.label, c.key])),
    "Command Palette": "⌘ K",
    "Go to File": "⌘ P",
    "Search Chats": "⌥ ⌘ P",
    "Actions Palette": "⇧ ⌘ P",
    "Go to Chat by Position": "⌘ 1-9",
    "Recent Chats": "⌃ Tab",
    "Find in Chat or Changes": "⌘ F",
    "Previous Chat": "⌥ ↑",
    "Next Chat": "⌥ ↓",
    "New Agent with Panel": "⌥ ⌘ N",
    "Open Workspace": "⌘ .",
    "Branch Selector": "⌥ ⌘ .",
    "Cycle Mode": "⇧ Tab",
    "Stop Agent": "⇧ ⌘ Backspace",
    Send: settings.commandEnter ? "⌘ Enter" : "Enter",
    "New line": settings.commandEnter ? "Enter" : "⇧ Enter",
  };
  const panels: Record<Section, Group[]> = {
    General: [
      {
        rows: [
          {
            title: "Local encrypted history",
            description: "Tex encrypts its copy of chats and file reviews on this Mac.",
            control: (
              <button className="setting-button" onClick={() => visit("Privacy")}>
                Privacy
              </button>
            ),
          },
          {
            title: "Default execution target",
            description: "Agents run in the project folder you choose.",
            control: "This Mac",
          },
        ],
      },
      { label: "Connections", rows: [gateway, ...connections] },
      {
        label: "App",
        rows: [
          {
            title: "Keyboard shortcuts",
            description: "Navigate, plan and send from the keyboard.",
            control: (
              <button className="setting-button" onClick={() => visit("Keyboard shortcuts")}>
                View
              </button>
            ),
          },
          {
            title: "Coding agents",
            description: "Check which coding CLIs Tex can launch.",
            control: (
              <button className="setting-button" onClick={() => visit("Agents")}>
                Manage
              </button>
            ),
          },
        ],
      },
    ],
    Appearance: [
      {
        rows: [
          toggle(
            "highContrast",
            "High contrast",
            "Increase contrast for labels, controls and separators.",
          ),
        ],
      },
      {
        label: "Agent Conversations",
        rows: [
          {
            title: "Chat Width",
            description: "Set the maximum width of agent conversations.",
            control: (
              <select
                aria-label="Chat Width"
                value={settings.wideChat ? "Wide" : "Normal"}
                onChange={(e) => actions.setPreference("wideChat", e.target.value === "Wide")}
              >
                <option>Normal</option>
                <option>Wide</option>
              </select>
            ),
          },
        ],
      },
      {
        label: "Typography",
        rows: [
          toggle(
            "compactSidebar",
            "Compact sidebar",
            "Reduce the height of project and chat rows.",
          ),
          toggle(
            "wrapCode",
            "Wrap Text in Code Blocks",
            "Keep long lines of code inside the message.",
          ),
        ],
      },
    ],
    Agents: [
      {
        label: "Conversation",
        rows: [
          toggle(
            "commandEnter",
            "Submit with ⌘ + Enter",
            "Press Enter for a new line and ⌘ + Enter to send.",
          ),
          toggle(
            "showUsage",
            "Usage Summary",
            "Show input and output tokens below the conversation.",
          ),
        ],
      },
      {
        label: "Coding agents",
        rows: [
          {
            title: "Local installations",
            description: "Sign in through your CLI. Tex uses its account and permission settings.",
            control: (
              <button className="setting-button" onClick={() => actions.refresh()}>
                Refresh agents
              </button>
            ),
          },
          ...agents.map((a) => ({
            title: names[a.agent],
            description: a.path ?? "Not found on PATH",
            control: a.path ? "Installed" : "Unavailable",
          })),
        ],
      },
    ],
    Models: [
      {
        label: "CLI defaults for this session",
        rows: agents.map((a) => ({
          title: names[a.agent],
          control: (
            <input
              type="text"
              aria-label={names[a.agent] + " model"}
              spellCheck={false}
              autoComplete="off"
              placeholder="CLI default"
              value={defaults[a.agent] ?? ""}
              onChange={(e) => setDefault(a.agent, e.target.value.trim())}
            />
          ),
        })),
      },
      { label: "Gateways", rows: [gateway, ...connections] },
      ...(!gateways.length
        ? []
        : [
            {
              label: "Model Picker",
              rows: [
                {
                  title: "Find a model",
                  control: (
                    <input
                      aria-label="Search gateway models"
                      type="search"
                      placeholder="Search models"
                      value={filter}
                      onChange={(e) => setFilter(e.target.value)}
                    />
                  ),
                },
                ...gateways.flatMap((g) =>
                  g.models
                    .filter((m) =>
                      [m, modelName(m, g), gatewayName(g)]
                        .join(" ")
                        .toLowerCase()
                        .includes(modelQuery),
                    )
                    .map((m) => ({
                      title: modelName(m, g),
                      description: g.url,
                      control: gatewayName(g),
                    })),
                ),
              ],
            },
          ]),
    ],
    Privacy: [
      {
        label: "This Mac",
        rows: [
          {
            title: "Local encrypted history",
            description:
              "SQLCipher encrypts chats, task history and pending file reviews. The key stays in macOS Keychain.",
            control: "On",
          },
          {
            title: "Tex analytics",
            description: "Tex has no analytics or cloud history service.",
            control: "Off",
          },
          {
            title: "Project files",
            description:
              "The Files panel lists project paths locally. The agent receives the paths you attach when you send.",
          },
        ],
      },
      {
        label: "Shared with your provider",
        rows: [
          {
            title: "Coding agents",
            description:
              "Each CLI manages its own permissions, telemetry and retention. Open only projects you trust.",
          },
          {
            title: "Direct gateways",
            description:
              "Your endpoint receives the prompt, recent messages, attached paths and tool results. Gateway keys stay in Keychain.",
          },
          {
            title: "Shell commands",
            description:
              "Direct shell tools run without a sandbox on this Mac. Review each command before approving it.",
          },
        ],
      },
    ],
    "Keyboard shortcuts": [
      {
        rows: Object.entries(keys).map(([title, key]) => ({
          title,
          control: (
            <>
              {key.split(" ").map((k) => (
                <kbd key={k}>{k}</kbd>
              ))}
            </>
          ),
        })),
      },
    ],
  };
  const visible = sections.flatMap(({ title }) => {
    if (!search && section !== title) return [];
    const groups = panels[title]
      .map((group) => ({
        ...group,
        rows: group.rows.filter((row) =>
          [title, group.label, row.title, row.description].some((v) =>
            v?.toLowerCase().includes(search),
          ),
        ),
      }))
      .filter((g) => g.rows.length);
    return groups.length ? [{ title, groups }] : [];
  });
  return (
    <div
      className="settings-window"
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing) return;
        const key = shortcut(e.nativeEvent);
        if (key === "⌘ F" || key === "⌘ K") {
          e.preventDefault();
          searchInput.current?.focus();
          searchInput.current?.select();
        } else if (key === "⌘ ," || key === "⌘ W") {
          e.preventDefault();
          close();
        } else if (key === "Escape" && e.target instanceof HTMLInputElement) {
          e.preventDefault();
          if (e.target === searchInput.current && query) setQuery("");
          else e.target.blur();
        }
      }}
    >
      <aside className="sidebar" aria-label="Settings navigation">
        <div className="window-controls" data-tauri-drag-region />
        <div className="sidebar-top">
          <button className="nav-row" onClick={close}>
            <ArrowLeft size={16} />
            Back
          </button>
          <label className="field-search">
            <Search size={14} />
            <input
              ref={searchInput}
              aria-label="Search Settings"
              type="search"
              placeholder="Search Settings"
              autoComplete="off"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </label>
          <nav className="section-group">
            {sections.map(({ title, icon: Icon }) => (
              <button
                key={title}
                className={"nav-row" + (!search && section === title ? " active" : "")}
                aria-current={!search && section === title ? "page" : undefined}
                onClick={() => visit(title)}
              >
                <Icon size={16} />
                {title}
              </button>
            ))}
          </nav>
        </div>
        <div className="sidebar-bottom">
          <button className="user-row" aria-label="Return to workspace" onClick={close}>
            <span className="user-left">
              <img src={brand} width={18} height={18} alt="" />
              Tex
            </span>
            <Gear size={16} />
          </button>
        </div>
      </aside>
      <div className="settings-scroll" key={section + search}>
        <div className="settings-container">
          {error && <p role="alert">{error}</p>}
          {!visible.length && <p className="muted">No matching settings</p>}
          {visible.map(({ title, groups }) => (
            <section className="settings-section" key={title}>
              <h1 className="section-heading">{title}</h1>
              {groups.map((group, i) => (
                <div key={group.label ?? i}>
                  {group.label && <h2>{group.label}</h2>}
                  <div className="settings-group">
                    {group.rows.map(({ title, description, control }, j) => (
                      <div className="setting-row" key={title + j}>
                        <div className="setting-info">
                          <div className="setting-title">{title}</div>
                          {description && <div className="setting-desc">{description}</div>}
                        </div>
                        {control && <div className="setting-control">{control}</div>}
                      </div>
                    ))}
                  </div>
                </div>
              ))}
            </section>
          ))}
        </div>
      </div>
      <div className="settings-drag" data-tauri-drag-region />
    </div>
  );
}
