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
import { useEffect, useMemo, useRef } from "react";
import {
  codeOf,
  commandOf,
  historyOwns,
  mainCode,
  numpadCode,
  shellOwns,
  useKeyState,
  type Bindings,
  type CommandId,
  type Stroke,
} from "./keys";
import { contextReader } from "./keys-context";
import { never, parseWhen, strokeKey, winnerOf, type KeyRule } from "./keys-rules";
import { useKeyFileReload } from "./keys-file";
import { hearUndoKey, holdUndoKey, releaseThreadUndo, undoClaimsFields, undoTakes } from "./sidebar-commands";

/**
 * The stroke as TanStack Hotkeys matches it: by the physical key, as keybindings.json and the shortcut sheet name keys, so option
 * on macOS or another layout's character does not move it. A key on no US position of its own, such as `~`, matches by
 * the character it types.
 */
export function toChord(stroke: Stroke): RawHotkeyChord {
  const modifiers = { ctrl: stroke.ctrl, alt: stroke.alt, shift: stroke.shift, meta: stroke.meta };
  const code = codeOf(stroke.key);
  return (code ? { code, ...modifiers } : { key: stroke.key, ...modifiers }) as RawHotkeyChord;
}

/** The stroke on the numpad, whose digits are End, arrows and the like while NumLock is off; null for other keys. */
function numpadChord(stroke: Stroke): RawHotkeyChord | null {
  const code = numpadCode(codeOf(stroke.key) ?? "");
  return code ? ({ ...toChord(stroke), code } as RawHotkeyChord) : null;
}

function presses(event: KeyboardEvent, stroke: Stroke) {
  if (matchesKeyboardEvent(event, toChord(stroke))) return true;
  const numpad = numpadChord(stroke);
  return !!numpad && mainCode(event) === codeOf(stroke.key) && matchesKeyboardEvent(event, numpad);
}

const UNDO: CommandId = "ade::UndoThreadChange";

/** The rule that runs where the focus is; a fresh undo notice's key works in a text field too, as in T3 Code. */
function winnerNow(rules: readonly KeyRule[], matches: (rule: KeyRule) => boolean) {
  const read = contextReader();
  const claimed =
    undoClaimsFields() &&
    winnerOf(
      rules,
      (rule) => rule.command === UNDO && matches(rule),
      (name) => name !== "editableFocus" && read(name),
    );
  return claimed || winnerOf(rules, matches, read);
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
  run: (id: CommandId, event?: KeyboardEvent) => void,
  skip: readonly CommandId[] = [],
): UseHotkeyDefinition[] {
  const source = bindings instanceof Map ? rulesOf(bindings) : bindings;
  // Dvorak types < and > on KeyW and KeyE. Keep the physical comma and period
  // first on AZERTY, where Comma can type ".". Explicit bindings still win.
  const fallbacks = new Set<KeyRule>();
  const rules = source.flatMap((rule) => {
    if (rule.origin.kind !== "default") return [rule];
    const key =
      rule.command === "ade::DecreaseEffort" && rule.stroke.key === ","
        ? "<"
        : rule.command === "ade::IncreaseEffort" && rule.stroke.key === "."
          ? ">"
          : null;
    if (!key) return [rule];
    const fallback = { ...rule, stroke: { ...rule.stroke, key } };
    fallbacks.add(fallback);
    return [rule, fallback];
  });
  // The press a winner was found for: TanStack reads `enabled` for every registration on each press.
  let decided: { event: Event; rule: KeyRule | null } | null = null;
  const winnerFor = (event: KeyboardEvent) => {
    if (decided?.event !== event)
      decided = {
        event,
        rule: winnerNow(rules, (rule) => {
          if (
            fallbacks.has(rule) &&
            (event.code === "Comma" || event.code === "Period" || event.key !== rule.stroke.key)
          )
            return false;
          return presses(event, rule.stroke);
        }),
      };
    return decided.rule;
  };
  return rules.flatMap((rule) => {
    if (skip.includes(rule.command as CommandId) || never(rule.when)) return [];
    const command = commandOf(rule.command as CommandId);
    if (!command) return [];
    const key = strokeKey(rule.stroke);
    const numpad = numpadChord(rule.stroke);
    return [toChord(rule.stroke), ...(numpad ? [numpad] : [])].map((hotkey) => ({
      hotkey,
      callback: (event: KeyboardEvent) => {
        // A held toggle would flicker, a held New session would make many.
        if (event.repeat && !command.repeats) return;
        if (rule.command === UNDO) holdUndoKey(event.code);
        run(rule.command as CommandId, event);
      },
      options: {
        // Read on each press, so the focus decides, and a disabled key goes on to the terminal, editor or field
        // untouched. Without the press, as in a test, the rules for the same key decide.
        enabled: () => {
          const press = currentPress();
          const won = press ? winnerFor(press) : winnerNow(rules, (each) => strokeKey(each.stroke) === key);
          if (won !== rule) return false;
          // With nothing to undo, or a dialog or the model picker over the list, the key stays the page's own.
          if (
            rule.command === UNDO &&
            (!undoTakes(press) ||
              !!document.querySelector("[aria-modal=true]:not(.sidebar-overlay)") ||
              contextReader()("modelPickerOpen"))
          )
            return false;
          if (
            press &&
            rule.command === "ade::ThreadDetails" &&
            typeof HTMLTextAreaElement !== "undefined" &&
            press.target instanceof HTMLTextAreaElement &&
            press.target.closest("[data-cli-worktree]") &&
            matchesKeyboardEvent(press, "Mod+Shift+B")
          )
            return false;
          // During a turn of the CLI its message field has Ctrl+B: the running command goes to the background.
          if (
            press &&
            rule.command === "ade::ToggleSidebar" &&
            typeof HTMLTextAreaElement !== "undefined" &&
            press.target instanceof HTMLTextAreaElement &&
            press.target.closest("[data-cli-turn]") &&
            matchesKeyboardEvent(press, "Control+B")
          )
            return false;
          // The list of saved sessions has the Control keys of the terminal's `/resume`, over the sidebar's Ctrl+B.
          if (
            press &&
            typeof Element !== "undefined" &&
            press.target instanceof Element &&
            press.target.closest("[data-saved-sessions]") &&
            (["Control+A", "Control+B", "Control+D", "Control+P", "Control+R"] as const).some((key) =>
              matchesKeyboardEvent(press, key),
            )
          )
            return false;
          // The open model picker owns Mod+D. Let the event reach its star, or a voice model's delete,
          // instead of opening the review tab during the capture phase.
          if (
            press &&
            typeof Element !== "undefined" &&
            press.target instanceof Element &&
            press.target.closest("[data-model-picker-content], [data-voice-models]") &&
            matchesKeyboardEvent(press, "Mod+D")
          )
            return false;
          // A command for the terminal, as New terminal on ctrl-n off macOS (T3 Code's terminal.new), outranks its
          // shell; the Message field's history search keeps plain ctrl-r from every command.
          return (!!command.overShell || !shellOwns(rule.stroke)) && !historyOwns(rule.stroke);
        },
        meta: { name: command.title, description: command.id },
      },
    }));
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
export function useCommandHotkeys(
  run: (id: CommandId, event?: KeyboardEvent) => void,
  { skip = [] }: { skip?: readonly CommandId[] } = {},
) {
  useKeyFileReload();
  const { rules } = useKeyState();
  const latest = useRef(run);
  latest.current = run;
  const skipped = skip.join(" ");
  const registered = useMemo(
    () =>
      definitions(rules, (id, event) => latest.current(id, event), skipped ? (skipped.split(" ") as CommandId[]) : []),
    [rules, skipped],
  );
  useEffect(() => {
    const undo = rules.filter((rule) => rule.command === UNDO).map((rule) => toChord(rule.stroke));
    const onKey = (event: KeyboardEvent) =>
      hearUndoKey(
        event,
        undo.some((chord) => matchesKeyboardEvent(event, chord)),
      );
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("input", releaseThreadUndo, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("input", releaseThreadUndo, true);
    };
  }, [rules]);
  // Several rules may share a key; only the one that wins a press is enabled for it.
  useHotkeys(registered, { capture: true, conflictBehavior: "allow" });
}
