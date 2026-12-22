// The shortcut sheet (#510): every command with its key, and a recorder that rebinds it in keybindings.json.
import { useQueryClient } from "@tanstack/react-query";
import { useHotkeyRecorder, type ParsedHotkeyChord } from "@tanstack/react-hotkeys";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useRef, useState } from "react";
import { setKeybinding } from "./ipc";
import {
  COMMANDS,
  useRuleContext,
  defaultStrokes,
  label,
  parse,
  ruleConflictOf,
  sameStroke,
  sameStrokes,
  useBindings,
  useKeyState,
  written,
  type CommandId,
  type Stroke,
} from "./keys";
import { editKeyFile, KEY_FILE_QUERY, useKeyFile } from "./keys-file";
import { resetCommand, setCommandKey } from "./keys-rules";

/** A chord TanStack's recorder took by its place in `keybindings.json`'s words; null for one it took by character. */
function fromParsed(chord: ParsedHotkeyChord) {
  return chord.code ? written({ ...chord, code: chord.code }) : null;
}

export function ShortcutSheet({
  open,
  close,
}: {
  open: boolean;
  close: () => void;
  /** Unused: the sheet reads every key, alternates included, from keybindings.json itself. */
  keys?: Map<CommandId, Stroke | null>;
}) {
  const client = useQueryClient();
  const bindings = useBindings();
  const { rules } = useKeyState();
  const context = useRuleContext();
  const legacy = !!useKeyFile().data?.legacy;
  const [recording, setRecording] = useState<CommandId | null>(null);
  const [error, setError] = useState("");
  const target = useRef<CommandId | null>(null);
  target.current = recording;

  /**
   * The command already on one of `strokes` where `id` runs, by the rules in force and their conditions, as the sheet
   * tells it; empty when they are all free.
   */
  const conflict = (id: CommandId, strokes: readonly Stroke[]) => {
    for (const stroke of strokes) {
      const other = ruleConflictOf(id, stroke, rules);
      if (other)
        return `${label(stroke)} is already assigned to ${other.title}. Choose another shortcut or remove that binding first.`;
    }
    return "";
  };

  // TanStack's recorder pauses every registered key while it listens, takes the key before the dialog sees it (Escape
  // stops the recording, not the dialog), skips an input method's composition, and records the key's place, as
  // keybindings.json names keys. A conflicting key leaves it recording for another try.
  const recorder = useHotkeyRecorder({
    recordBy: "code",
    validate: (_hotkey, recorderContext) => {
      const id = target.current;
      const text = fromParsed(recorderContext.parsedChord);
      const stroke = text && parse(text);
      if (!id || !stroke) return false;
      return conflict(id, [stroke]) || true;
    },
    onReject: (rejection) => rejection.message && setError(rejection.message),
    onRecord: (_hotkey, recorderContext) => {
      const id = target.current;
      if (!id) return;
      const text = fromParsed(recorderContext.parsedChord);
      if (!text) return;
      const defaults = defaultStrokes(id, context);
      // The default key recorded again is the default, alternates and all, as Reset leaves it.
      void save(id, text, sameStroke(parse(text), defaults[0] ?? null));
    },
    onCancel: () => setRecording(null),
    // Backspace with nothing recorded stops; Remove takes a key away.
    onClear: () => setRecording(null),
  });

  // Saved into keybindings.json as it is on disk at the click, so an edit made there by hand meanwhile stays: the gpui
  // object keeps the key or null gpui reads, T3 Code's array a rule. An app from before keybinding_file saves the
  // object's line through set_keybinding.
  const save = async (id: CommandId, key: string | null, isDefault: boolean) => {
    const strokes = isDefault ? defaultStrokes(id, context) : key ? [parse(key)!] : [];
    const taken = conflict(id, strokes);
    setRecording(null);
    if (taken) return setError(taken);
    try {
      if (legacy) {
        await setKeybinding(id, key, isDefault);
        await client.invalidateQueries({ queryKey: KEY_FILE_QUERY });
      } else
        await editKeyFile(client, context, (state) =>
          isDefault ? resetCommand(state, id) : setCommandKey(state, context, id, key),
        );
      setError("");
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    }
  };

  const record = (id: CommandId) => {
    setError("");
    setRecording(id);
    target.current = id;
    recorder.startRecording();
  };
  const stop = () => {
    recorder.stopRecording();
    setRecording(null);
  };

  return (
    <Dialog open={open} onOpenChange={(next) => !next && close()}>
      <DialogPopup className="w-[40rem] max-w-[90vw]">
        <DialogHeader title="Keyboard shortcuts" description="Saved to ~/.agents/app/keybindings.json." />
        <DialogBody>
          {error && (
            <p role="alert" className="mb-2 text-sm text-danger">
              {error}
            </p>
          )}
          <ul className="max-h-[60vh] overflow-y-auto">
            {COMMANDS.map((command) => {
              const strokes = bindings.get(command.id) ?? [];
              const changed = !sameStrokes(strokes, defaultStrokes(command.id, context));
              const shown = strokes.length ? strokes.map(label).join(", ") : "None";
              const active = recording === command.id && recorder.isRecording;
              return (
                <li key={command.id} aria-label={command.title} className="flex items-center gap-2 py-1 text-sm">
                  <span className="flex-1 truncate">{command.title}</span>
                  {/* One button that records in place, so the keys stay in the dialog after a key lands. */}
                  <button
                    data-recording={active || undefined}
                    title="Change"
                    onClick={() => (active ? stop() : record(command.id))}
                    onBlur={() => active && stop()}
                    className="min-w-20 rounded-md border border-border px-2 py-0.5 text-xs text-secondary hover:text-foreground data-recording:border-accent data-recording:text-foreground"
                  >
                    {active ? "Press a key..." : shown}
                  </button>
                  <button
                    disabled={!strokes.length}
                    onClick={() => void save(command.id, null, !defaultStrokes(command.id, context).length)}
                    className="rounded-md px-1.5 py-0.5 text-xs text-secondary hover:text-foreground disabled:opacity-40"
                  >
                    Remove
                  </button>
                  <button
                    disabled={!changed}
                    onClick={() => void save(command.id, null, true)}
                    className="rounded-md px-1.5 py-0.5 text-xs text-secondary hover:text-foreground disabled:opacity-40"
                  >
                    Reset
                  </button>
                </li>
              );
            })}
          </ul>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
