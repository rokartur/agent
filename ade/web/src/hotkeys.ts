// The window's commands on their keys, through TanStack Hotkeys: one registration per rule of keybindings.json, read
// live from the file the shortcut sheet and Settings → Keyboard shortcuts write, so a change works on the next press.
// Of the rules a press matches, the last one whose `when` holds runs, as T3 Code's resolveShortcutCommand: each
// registration is enabled only while its rule is that one.
import {
  matchesKeyboardEvent,
  useHotkeys,
  type RawHotkeyChord,
  type UseHotkeyDefinition,
} from "@tanstack/react-hotkeys";
import { useMemo, useRef } from "react";
import {
  codeOf,
  commandOf,
  historyOwns,
  shellOwns,
  useKeyState,
  type Bindings,
  type CommandId,
  type Stroke,
} from "./keys";
import { contextReader } from "./keys-context";
import { never, parseWhen, strokeKey, winnerOf, type KeyRule } from "./keys-rules";
import { useKeyFileReload } from "./keys-file";

/**
 * The stroke as TanStack Hotkeys matches it: by the physical key, as gpui and the shortcut sheet name keys, so option
 * on macOS or another layout's character does not move it. A key on no US position of its own, such as `~`, matches by
 * the character it types.
 */
export function toChord(stroke: Stroke): RawHotkeyChord {
  const modifiers = { ctrl: stroke.ctrl, alt: stroke.alt, shift: stroke.shift, meta: stroke.meta };
  const code = codeOf(stroke.key);
  return (code ? { code, ...modifiers } : { key: stroke.key, ...modifiers }) as RawHotkeyChord;
}

/** The keydown being dispatched, which TanStack reads `enabled` for; none outside a browser. */
function currentPress(): KeyboardEvent | undefined {
  if (typeof window === "undefined") return undefined;
  const event = (window as { event?: Event }).event;
  return event?.type === "keydown" && "key" in event ? (event as KeyboardEvent) : undefined;
}

/** The rules of `bindings` with each command's own condition, for a caller that has keys and no rules. */
function rulesOf(bindings: Bindings): KeyRule[] {
  return [...bindings].flatMap(([id, strokes]) => {
    const command = commandOf(id);
    const text = (command as { when?: string }).when ?? command.context;
    const when = text ? (parseWhen(text) ?? undefined) : undefined;
    return strokes.map((stroke) => ({ command: id, stroke, key: "", when, origin: { kind: "default" as const } }));
  });
}

/**
 * One registration per rule, but those of the commands in `skip` and those that `when: false` unassigns, each with the
 * checks a key press makes before its command runs.
 */
export function definitions(
  bindings: Bindings | readonly KeyRule[],
  run: (id: CommandId) => void,
  skip: readonly CommandId[] = [],
): UseHotkeyDefinition[] {
  const rules = bindings instanceof Map ? rulesOf(bindings) : bindings;
  // The press a winner was found for: TanStack reads `enabled` for every registration on each press.
  let decided: { event: Event; rule: KeyRule | null } | null = null;
  const winnerFor = (event: KeyboardEvent) => {
    if (decided?.event !== event)
      decided = {
        event,
        rule: winnerOf(rules, (rule) => matchesKeyboardEvent(event, toChord(rule.stroke)), contextReader()),
      };
    return decided.rule;
  };
  return rules.flatMap((rule) => {
    if (skip.includes(rule.command as CommandId) || never(rule.when)) return [];
    const command = commandOf(rule.command as CommandId);
    if (!command) return [];
    const key = strokeKey(rule.stroke);
    return [
      {
        hotkey: toChord(rule.stroke),
        callback: (event: KeyboardEvent) => {
          // A held toggle would flicker, a held New session would make many.
          if (event.repeat && !command.repeats) return;
          run(rule.command as CommandId);
        },
        options: {
          // Read on each press, so the focus decides, and a disabled key goes on to the terminal, editor or field
          // untouched. Without the press, as in a test, the rules for the same key decide.
          enabled: () => {
            const press = currentPress();
            const won = press
              ? winnerFor(press)
              : winnerOf(rules, (each) => strokeKey(each.stroke) === key, contextReader());
            if (won !== rule) return false;
            // A command for the terminal, as New terminal on ctrl-n off macOS (T3 Code's terminal.new), outranks its
            // shell; the Message field's history search keeps plain ctrl-r from every command.
            return (!!command.overShell || !shellOwns(rule.stroke)) && !historyOwns(rule.stroke);
          },
          meta: { name: command.title, description: command.id },
        },
      },
    ];
  });
}

/**
 * Runs each command on its keys under keybindings.json's rules, reloading them when the file changes. Capture, so the
 * terminal's xterm and the editor's CodeMirror, which stop the keys they take, see a command's key only when no rule
 * takes it. TanStack leaves a key alone while an input method composes, while the shortcut recorder listens, and a
 * menu's, list's or field's own keys to them.
 *
 * Quit is held while agents work, so the workspace's useQuitHold takes its key: pass it in `skip`.
 */
export function useCommandHotkeys(run: (id: CommandId) => void, { skip = [] }: { skip?: readonly CommandId[] } = {}) {
  useKeyFileReload();
  const { rules } = useKeyState();
  const latest = useRef(run);
  latest.current = run;
  const skipped = skip.join(" ");
  const registered = useMemo(
    () => definitions(rules, (id) => latest.current(id), skipped ? (skipped.split(" ") as CommandId[]) : []),
    [rules, skipped],
  );
  // Several rules may share a key; only the one that wins a press is enabled for it.
  useHotkeys(registered, { capture: true, conflictBehavior: "allow" });
}
