import { describe, expect, it } from "vitest";
import { VIM_START, vimKey, vimNormal, vimOnTags, type Vim } from "./composer-vim";

/** Types `keys` in NORMAL mode; `|` marks the caret in the text given and returned. */
function type(marked: string, keys: string, from: Partial<Vim> = {}) {
  let vim: Vim = { ...VIM_START, mode: "normal", ...from };
  let at = marked.indexOf("|");
  let text = marked.replace("|", "");
  for (const key of keys) {
    const step = vimKey(vim, key, text, at);
    if (!step) throw new Error(`${key} was left to the field`);
    vim = step.vim;
    if (step.edit) ({ text, start: at } = step.edit);
  }
  return { ...vim, shown: text.slice(0, at) + "|" + text.slice(at) };
}

describe("the composer's Vim keys", () => {
  it("does what the CLI's own test types", () => {
    // cli/src/tui/tests/app.rs: vim_mode_toggle_esc_to_normal_and_motions_and_operators
    const text = "alpha beta gamma";
    const normal = vimNormal(VIM_START, text, text.length);
    expect([normal.vim.mode, normal.edit!.start]).toEqual(["normal", text.length - 1]);
    expect(type("alpha beta gamm|a", "0dw").shown).toBe("| beta gamma");
    const cut = type("alpha beta gamm|a", "dd");
    expect(cut.shown).toBe("|");
    expect(cut.register).toBe("alpha beta gamma");
    expect(type(cut.shown, "p", cut).shown).toBe("alpha beta gamma|");
  });

  it.each([
    ["ab|c", "h", "a|bc"],
    ["|abc", "l", "a|bc"],
    ["one\ntw|o", "k", "on|e\ntwo"],
    ["lon|g\na\nlast", "j", "long\na|\nlast"],
    ["|a.b c", "w", "a.b| c"],
    ["a b.c|", "b", "a |b.c"],
    ["|alpha beta", "e", "alph|a beta"],
    ["  on|e", "0", "|  one"],
    ["  on|e", "^", "  |one"],
    ["o|ne\ntwo", "$", "one|\ntwo"],
    ["one\nt|wo", "gg", "|one\ntwo"],
    ["|one\ntwo", "G", "one\n|two"],
    ["a|bc", "x", "a|c"],
    ["a|\nb", "x", "a|b"],
    ["ab|", "x", "ab|"],
    ["a\n|b", "X", "a|b"],
    ["|ab", "X", "|ab"],
    ["a\n|b", "d0", "a|b"],
    ["ab|c", "X", "a|c"],
    ["on|e two\nthree", "D", "on|\nthree"],
    ["one t|wo", "d$", "one t|"],
    ["one t|wo", "d0", "|wo"],
    ["one\nt|wo\nthree", "dd", "one\n|three"],
    ["one\nt|wo", "dd", "|one"],
    ["|\none", "dd", "|one"],
    ["|one\n  two", "J", "|one two"],
    ["o|ne two", "yyP", "oone two|ne two"],
    ["🙂|a", "h", "|🙂a"],
    ["|🙂a", "x", "|a"],
    ["a|b", "dzx", "a|"],
  ])("%s typing %s gives %s", (before, keys, after) => {
    expect(type(before, keys)).toMatchObject({ shown: after, mode: "normal", pending: "" });
  });

  it.each([
    ["a|b", "i", "a|b"],
    ["  a|b", "I", "  |ab"],
    ["a|b", "a", "ab|"],
    ["|ab\nc", "A", "ab|\nc"],
    ["a|b\nc", "o", "ab\n|\nc"],
    ["a\nb|c", "O", "a\n|\nbc"],
    ["one t|wo", "C", "one t|"],
    ["|one two", "cw", "| two"],
    ["on|e\ntwo", "cc", "|\ntwo"],
    ["one t|wo", "c$", "one t|"],
  ])("%s typing %s goes on in INSERT with %s", (before, keys, after) => {
    expect(type(before, keys)).toMatchObject({ shown: after, mode: "insert", pending: "" });
  });

  it("asks the field to undo and leaves named keys to it", () => {
    const vim: Vim = { ...VIM_START, mode: "normal" };
    expect(vimKey(vim, "u", "a", 0)).toEqual({ vim, undo: true });
    for (const key of ["Enter", "Escape", "ArrowUp", "Backspace"]) expect(vimKey(vim, key, "a", 0)).toBeNull();
    // A key NORMAL mode does not know must not type itself.
    expect(vimKey(vim, "Z", "a", 0)).toEqual({ vim });
  });

  it("takes a paste tag as one character and keeps what it stands for in the register", () => {
    const tag = "[Pasted text #1 +4 lines]";
    const pastes = new Map([[tag, "a\nb\nc\nd"]]);
    const text = `see ${tag} now`;
    const press = (key: string, caret: number, vim: Vim = { ...VIM_START, mode: "normal" }) =>
      vimOnTags(pastes, vim, text, caret, (vim, text, caret) => vimKey(vim, key, text, caret))!;
    expect(press("l", 4).edit!.start).toBe(4 + tag.length);
    expect(press("h", 4 + tag.length).edit!.start).toBe(4);
    expect(press("x", 4).edit).toEqual({ text: "see  now", start: 4, end: 4 });
    const cut = press("D", 4);
    expect(cut.edit).toEqual({ text: "see ", start: 4, end: 4 });
    expect(cut.vim.register).toBe("a\nb\nc\nd now");
    expect(press("p", 0, { ...VIM_START, mode: "normal", register: "+" }).edit!.text).toContain(tag);
    // Esc after a tag at the end stands on the tag, not in it.
    expect(vimOnTags(pastes, VIM_START, `see ${tag}`, 4 + tag.length, vimNormal).edit!.start).toBe(4);
    // A tag nobody pasted is text like any other.
    expect(
      vimOnTags(new Map(), VIM_START, tag, 0, (vim, text, caret) => vimKey(vim, "x", text, caret))!.edit!.text,
    ).toBe(tag.slice(1));
  });
});
