import type { KeyboardEvent } from "react";

export function focusMenu(menu: HTMLDivElement | null) {
  menu?.focus({ preventScroll: true });
}

// Keep focus in the search field while moving through enabled choices.
export function menuKey(e: KeyboardEvent<HTMLDivElement>) {
  if (
    e.nativeEvent.isComposing ||
    e.defaultPrevented ||
    e.ctrlKey ||
    e.altKey ||
    e.metaKey ||
    e.shiftKey
  )
    return;
  if (e.target instanceof HTMLInputElement && e.target.type !== "search") return;
  const menu = e.currentTarget;
  const buttons = Array.from(menu.querySelectorAll<HTMLButtonElement>(".model-option:enabled"));
  const previous = menu.querySelector<HTMLButtonElement>("[data-pointed]");
  const current =
    previous ??
    buttons.find((b) => b === e.target) ??
    buttons.find((b) => b.classList.contains("selected"));
  if (e.key === "Enter") {
    if (e.target instanceof HTMLButtonElement && !previous) return;
    e.preventDefault();
    (current ?? buttons[0])?.click();
    return;
  }
  if (!buttons.length || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return;
  e.preventDefault();
  const down = e.key === "ArrowDown";
  const index = current ? buttons.indexOf(current) : down ? -1 : 0;
  const next = buttons[(index + buttons.length + (down ? 1 : -1)) % buttons.length];
  previous?.removeAttribute("data-pointed");
  next?.setAttribute("data-pointed", "");
  next?.scrollIntoView({ block: "nearest" });
}

export function clearPointed(menu: HTMLElement) {
  menu.querySelector("[data-pointed]")?.removeAttribute("data-pointed");
}

export const menuEvents = {
  onKeyDown: menuKey,
  onInput: (e: React.FormEvent<HTMLDivElement>) => clearPointed(e.currentTarget),
  onMouseMove: (e: React.MouseEvent<HTMLDivElement>) => clearPointed(e.currentTarget),
};
