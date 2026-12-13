import {
  ArrowLeft,
  ArrowRight,
  Archive,
  Blocks,
  Box,
  Diff,
  File,
  FolderOpen,
  Keyboard,
  Inbox,
  GitPullRequest,
  PanelLeft,
  PanelRight,
  Plus,
  Send,
  Settings,
  Star,
  Terminal,
  TextCursorInput,
  type LucideIcon,
} from "lucide-react";

export const commands = [
  { label: "Go Back", key: "⌘ [", icon: ArrowLeft },
  { label: "Go Forward", key: "⌘ ]", icon: ArrowRight },
  { label: "New Agent", key: "⌘ N", icon: Send },
  { label: "Inbox", key: "⇧ ⌘ K", icon: Inbox },
  { label: "Pull Requests", key: "⇧ ⌘ R", icon: GitPullRequest },
  { label: "Open Folder", key: "⌘ O", icon: FolderOpen },
  { label: "Select Model", key: "⌘ /", icon: Box },
  { label: "Focus Chat Input", key: "⌘ I", icon: TextCursorInput },
  { label: "Review Changes", key: "⌘ E", icon: Diff },
  { label: "Browse Files", key: "⌘ G", icon: File },
  { label: "Toggle Sidebar", key: "⌘ B", icon: PanelLeft },
  { label: "Toggle Apps Panel", key: "⌥ ⌘ B", icon: PanelRight },
  { label: "New Tab", key: "⌘ T", icon: Plus },
  { label: "Archive", key: "⇧ ⌘ E", icon: Archive },
  { label: "Models", key: "", icon: Blocks },
  { label: "Skills", key: "", icon: Star },
  { label: "Connect CLI", key: "", icon: Terminal },
  { label: "Settings", key: "⌘ ,", icon: Settings },
  { label: "Keyboard shortcuts", key: "⌃ ⇧ /", icon: Keyboard },
] as const satisfies ReadonlyArray<{ label: string; key: string; icon: LucideIcon }>;

export type Command = (typeof commands)[number]["label"];
export const commandKeys = new Map<string, Command>(
  commands.filter((c) => c.key).map((c) => [c.key, c.label]),
);

export const palettes = {
  "⌘ K": "All",
  "⌘ P": "Files",
  "⌥ ⌘ P": "Chats",
  "⇧ ⌘ P": "Actions",
} as const;
export type SearchTab = (typeof palettes)[keyof typeof palettes];

export function paletteFor(key: string) {
  return Object.entries(palettes).find(([binding]) => binding === key)?.[1];
}

const punctuation: Record<string, string> = {
  BracketLeft: "[",
  BracketRight: "]",
  Slash: "/",
  Period: ".",
  Comma: ",",
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
};

export function shortcut(event: KeyboardEvent) {
  const { code, key, shiftKey, altKey, metaKey, ctrlKey } = event;
  // Option can turn the printable key into a different character on macOS.
  const letter =
    punctuation[code] ??
    (code.startsWith("Key") ? code.slice(3) : key.length === 1 ? key.toUpperCase() : key);
  const control = ctrlKey && (navigator.platform.startsWith("Mac") || metaKey || code === "Tab");
  return [
    control && "⌃",
    altKey && "⌥",
    shiftKey && "⇧",
    (metaKey || (ctrlKey && !control)) && "⌘",
    letter,
  ]
    .filter(Boolean)
    .join(" ");
}
