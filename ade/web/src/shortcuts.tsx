// The shortcut sheet (#510): every command with its key, and a recorder that rebinds it in keybindings.json.
import { useQueryClient } from "@tanstack/react-query";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useState } from "react";
import { setKeybinding } from "./ipc";
import { COMMANDS, label, parse, recorded, sameStroke, type CommandId, type Stroke } from "./keys";

export function ShortcutSheet({
  open,
  close,
  keys,
}: {
  open: boolean;
  close: () => void;
  keys: Map<CommandId, Stroke | null>;
}) {
  const client = useQueryClient();
  const [recording, setRecording] = useState<CommandId | null>(null);
  const [error, setError] = useState("");
  const save = async (id: CommandId, key: string | null, isDefault: boolean, stroke: Stroke | null) => {
    const conflict =
      stroke && COMMANDS.find((other) => other.id !== id && sameStroke(keys.get(other.id) ?? null, stroke));
    if (conflict && stroke) {
      setError(
        `${label(stroke)} is already assigned to ${conflict.title}. Choose another shortcut or remove that binding first.`,
      );
      return;
    }
    setRecording(null);
    const query = ["keybindings"];
    const next = { ...client.getQueryData<Record<string, string | null>>(query) };
    if (isDefault) delete next[id];
    else next[id] = key;
    const pending = client.setQueryData(query, next);
    try {
      const overrides = await setKeybinding(id, key, isDefault);
      if (client.getQueryData(query) === pending) client.setQueryData(query, overrides);
      setError("");
    } catch (failure) {
      await client.invalidateQueries({ queryKey: query });
      setError(String(failure));
    }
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
              const key = keys.get(command.id) ?? null;
              const fallback = command.key ? parse(command.key) : null;
              const changed = !sameStroke(key, fallback);
              const shown = key ? label(key) : "None";
              return (
                <li key={command.id} aria-label={command.title} className="flex items-center gap-2 py-1 text-sm">
                  <span className="flex-1 truncate">{command.title}</span>
                  {/* One button that records in place, so the keys stay in the dialog after a key lands. */}
                  <button
                    data-recording={recording === command.id || undefined}
                    title="Change"
                    onClick={() => setRecording(command.id)}
                    onBlur={() => setRecording(null)}
                    onKeyDown={(event) => {
                      if (recording !== command.id) return;
                      event.preventDefault();
                      // The dialog closes on Escape too; here it only stops the recording.
                      event.stopPropagation();
                      if (event.key === "Escape") return setRecording(null);
                      const text = recorded(event.nativeEvent);
                      if (!text) return;
                      const stroke = parse(text);
                      if (!stroke) return;
                      void save(command.id, text, sameStroke(stroke, fallback), stroke);
                    }}
                    className="min-w-20 rounded-md border border-border px-2 py-0.5 text-xs text-secondary hover:text-foreground data-recording:border-accent data-recording:text-foreground"
                  >
                    {recording === command.id ? "Press a key..." : shown}
                  </button>
                  <button
                    disabled={!key}
                    onClick={() => void save(command.id, null, fallback === null, null)}
                    className="rounded-md px-1.5 py-0.5 text-xs text-secondary hover:text-foreground disabled:opacity-40"
                  >
                    Remove
                  </button>
                  <button
                    disabled={!changed}
                    onClick={() => void save(command.id, null, true, fallback)}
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
