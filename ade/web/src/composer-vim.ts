import type { Edit } from "./composer-markdown";
import { expandPastes, tagsAsOne, type Pastes } from "./composer-pastes";

export type VimMode = "insert" | "normal";
export type Vim = { mode: VimMode; pending: string; register: string };
/** What a key did: the field's text and selection, or `undo` for the field's own undo, and the state after it. */
type VimStep = { vim: Vim; edit?: Edit; undo?: true };

export const VIM_START: Vim = { mode: "insert", pending: "", register: "" };

const back = (text: string, at: number) => at - ((text.codePointAt(at - 2) ?? 0) > 0xffff ? 2 : 1);
const next = (text: string, at: number) => at + ((text.codePointAt(at) ?? 0) > 0xffff ? 2 : 1);

/**
 * `run` on a text whose paste tags are one character each, as they are to every other key: half a tag would stand for
 * nothing. The register keeps what a tag stands for, so it can be put anywhere, and after the message is sent.
 */
export function vimOnTags<Step extends VimStep | null>(
  pastes: Pastes,
  vim: Vim,
  text: string,
  caret: number,
  run: (vim: Vim, text: string, caret: number) => Step,
): Step {
  const tags = tagsAsOne(text, caret, pastes);
  if (!tags) return run(vim, text, caret);
  const step = run(vim, tags.text, tags.caret);
  if (!step) return step;
  const register = expandPastes(tags.whole(step.vim.register), pastes);
  const { edit } = step;
  const at = (index: number) => tags.whole(edit!.text.slice(0, index)).length;
  return {
    ...step,
    vim: { ...step.vim, register },
    edit: edit && { text: tags.whole(edit.text), start: at(edit.start), end: at(edit.end) },
  };
}

/** Esc in INSERT: the caret stands on the last character, not after it. */
export function vimNormal(vim: Vim, text: string, caret: number): VimStep {
  const from = text.lastIndexOf("\n", caret - 1) + 1;
  const ends = caret === text.length || text[caret] === "\n";
  const at = ends && caret > from ? back(text, caret) : caret;
  return { vim: { ...vim, mode: "normal", pending: "" }, edit: { text, start: at, end: at } };
}

/**
 * One key in NORMAL mode, mirroring `vim_normal_key` in cli/src/tui/editor.rs so both composers read keys the same way.
 * Words are runs without spaces and never cross a line. Null leaves the key to the field: arrows, Enter, Escape and
 * every shortcut with a command key.
 */
export function vimKey(vim: Vim, key: string, text: string, caret: number): VimStep | null {
  if (key.length !== 1) return null;
  const start = caret === 0 ? 0 : text.lastIndexOf("\n", caret - 1) + 1;
  const newline = text.indexOf("\n", caret);
  const end = newline < 0 ? text.length : newline;
  const blank = (at: number) => /\s/.test(text[at]!);
  const wordEnd = () => {
    let at = caret;
    while (at < end && blank(at)) at++;
    while (at < end && !blank(at)) at++;
    return at;
  };
  const indent = () => {
    let at = start;
    while (at < end && blank(at)) at++;
    return at;
  };
  const after = Math.min(end, caret < end ? next(text, caret) : caret);
  const step = (at: number, changed = text, state: Partial<Vim> = {}): VimStep => ({
    vim: { ...vim, pending: "", ...state },
    edit: { text: changed, start: at, end: at },
  });
  const insert = { mode: "insert" } as const;
  const cut = (from: number, to: number, state: Partial<Vim> = {}, at = from) =>
    step(at, text.slice(0, from) + text.slice(to), { register: text.slice(from, to) || vim.register, ...state });
  const paste = (at: number) => step(at + vim.register.length, text.slice(0, at) + vim.register + text.slice(at));
  /** Backspace: a character, or at a line start the line break before it. */
  const backspace = () => {
    const at = caret > 0 ? back(text, caret) : 0;
    return step(at, text.slice(0, at) + text.slice(caret));
  };
  const line = (row: number) => {
    // The column stays, as far as the other line has it.
    const from = row < start ? text.lastIndexOf("\n", row - 1) + 1 : row;
    const stop = text.indexOf("\n", from);
    return step(Math.min(from + caret - start, stop < 0 ? text.length : stop));
  };

  switch (vim.pending + key) {
    case "gg":
      return step(0);
    case "dd": {
      const last = end === text.length;
      // The line goes with one line break; the caret opens the line that takes its place.
      const from = last && start > 0 ? start - 1 : start;
      const at = last && start > 0 ? text.lastIndexOf("\n", start - 2) + 1 : start;
      return cut(
        from,
        last ? end : end + 1,
        { register: text.slice(start, end) || vim.register },
        start > 1 ? at : from,
      );
    }
    case "cc":
      return cut(start, end, insert);
    case "yy":
      return { vim: { ...vim, pending: "", register: text.slice(start, end) || vim.register } };
    case "dw":
      return cut(caret, wordEnd());
    case "cw":
      return cut(caret, wordEnd(), insert);
    case "d$":
      return cut(caret, end);
    case "c$":
      return cut(caret, end, insert);
    case "d0":
      // As in the terminal, a line start joins the line to the one before it.
      return caret > start ? cut(start, caret) : backspace();
  }
  if (vim.pending) return { vim: { ...vim, pending: "" } };

  switch (key) {
    case "h":
      return step(caret > 0 ? back(text, caret) : 0);
    case "l":
      return step(caret < text.length ? next(text, caret) : caret);
    case "k":
      return start === 0 ? step(caret) : line(start - 1);
    case "j":
      return newline < 0 ? step(caret) : line(newline + 1);
    case "w":
      return step(wordEnd());
    case "b": {
      let at = caret;
      while (at > start && blank(at - 1)) at--;
      while (at > start && !blank(at - 1)) at--;
      return step(at);
    }
    case "e":
      return step(wordEnd() > start ? back(text, wordEnd()) : start);
    case "0":
      return step(start);
    case "^":
      return step(indent());
    case "$":
      return step(end);
    case "G":
      return step(text.lastIndexOf("\n") + 1);
    case "i":
      return step(caret, text, insert);
    case "I":
      return step(indent(), text, insert);
    case "a":
      return step(after, text, insert);
    case "A":
      return step(end, text, insert);
    case "o":
      return step(end + 1, text.slice(0, end) + "\n" + text.slice(end), insert);
    case "O":
      return step(start, text.slice(0, start) + "\n" + text.slice(start), insert);
    case "x": {
      const to = caret < text.length ? next(text, caret) : caret;
      return step(caret, text.slice(0, caret) + text.slice(to));
    }
    case "X":
      return backspace();
    case "D":
      return cut(caret, end);
    case "C":
      return cut(caret, end, insert);
    case "p":
      return paste(after);
    case "P":
      return paste(caret);
    case "u":
      return { vim, undo: true };
    case "J": {
      if (newline < 0) return step(caret);
      const rest = text.slice(end + 1).replace(/^[^\S\n]+/, "");
      const space = end > start && rest && rest[0] !== "\n" ? " " : "";
      return step(caret, text.slice(0, end) + space + rest);
    }
    case "d":
    case "c":
    case "y":
    case "g":
      return { vim: { ...vim, pending: key } };
  }
  return { vim };
}
