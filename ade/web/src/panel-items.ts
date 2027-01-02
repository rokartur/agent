import { isScratch } from "./navigation";
import type { SessionInfo } from "./ipc";

/** Something the right panel can open: a row of the plus menu and of the empty panel, `key` its letter in both. */
export type PanelItem = {
  label: string;
  key: string;
  /** Why it cannot be opened now, in the menu and in the empty panel. */
  off?: { menu: string; empty: string };
  onSelect: () => void;
};

const NO_REPOSITORY = {
  menu: "Diff is only available for threads in Git repositories.",
  empty: "Available for Git repositories.",
};
const NO_FORGE = {
  menu: "Pull requests are only available for projects on this computer.",
  empty: "Available for projects on this computer.",
};
const NO_LINKS = {
  menu: "Linked items are only available for projects on this computer.",
  empty: "Available for projects on this computer.",
};
const NO_MESSAGE = {
  menu: "Side chats start after the first message.",
  empty: "Available after the first message.",
};

/** What the panel of `chat` cannot open now, by the letter of its item. */
export function offItems(chat: SessionInfo, here: boolean): Record<string, PanelItem["off"]> {
  return {
    D: isScratch(chat) ? NO_REPOSITORY : undefined,
    P: here ? undefined : NO_FORGE,
    L: here ? undefined : NO_LINKS,
    S: chat.pristine ? NO_MESSAGE : undefined,
  };
}

export const choicesOf = <T extends PanelItem>(items: readonly T[]) => items.filter((item) => !item.off);

export const letterItem = <T extends PanelItem>(items: readonly T[], letter: string) =>
  choicesOf(items).find((item) => item.key === letter.toUpperCase());

/** The row an arrow, Home or End goes to from `at` of `count`, around the ends; -1 stands for none. */
export function nextChoice(key: string, at: number, count: number) {
  if (!count) return undefined;
  if (key === "Home") return 0;
  if (key === "End") return count - 1;
  if (key === "ArrowDown" || key === "ArrowRight") return (at + 1) % count;
  if (key === "ArrowUp" || key === "ArrowLeft") return at <= 0 ? count - 1 : at - 1;
  return undefined;
}
