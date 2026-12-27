// A secret the user adds to a message, after T3 Code's `AddSecretDialog.tsx` and `PastedSecretChips.tsx` at 431cfeb1.
// The value goes from the dialog to a private file. The draft holds only the line that names the file, so the stash,
// the queue and a failed send carry it as text, and the chips are read from that text.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { useQuery } from "@tanstack/react-query";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { useMemo, useRef, useState } from "react";
import { CHIP_ACTION } from "./composer-citation-chips";
import { Icon } from "./icon";
import { nameProblem, savedKey, savedKeys, withoutKey, type SavedKey } from "./pasted-keys";
import { forgetKey, secureKey, secureReference } from "./saved-keys";
import { PRIVACY, SecretInput } from "./secret-request-card";

type Draft = {
  session: string;
  /** The session runs on another computer, which cannot read a file saved here. */
  remote: boolean;
  /** Writes a line where the caret is. */
  insert: (line: string) => void;
  setText: (change: (text: string) => string) => void;
  report: (error: unknown) => void;
};

export type ComposerSecrets = NonNullable<ReturnType<typeof useComposerSecrets>>;

/** The secrets of a draft; null outside the app, where nothing can be saved to this computer. */
export function useComposerSecrets({ session, remote, insert, setText, report }: Draft) {
  const [open, setOpen] = useState<SavedKey | "new" | null>(null);
  if (!isTauri()) return null;
  const save = (name: string, path: string) => {
    const line = savedKey(name, path);
    if (open === "new") insert(line + " ");
    else if (open) {
      setText((text) => text.replaceAll(open.line, () => line));
      if (path !== open.path) forgetKey(open.path).catch(report);
    }
    setOpen(null);
  };
  return {
    add: () => setOpen("new"),
    change: (key: SavedKey) => setOpen(key),
    // Set as a whole, not typed: undo must not bring back a line whose file is gone.
    remove: (key: SavedKey) => {
      setText((text) => withoutKey(text, key));
      forgetKey(key.path).catch(report);
    },
    dialog: open && (
      <SecretDialog
        session={session}
        remote={remote}
        changed={open === "new" ? null : open}
        onSave={save}
        onClose={() => setOpen(null)}
      />
    ),
  };
}

const TYPED = { value: "", label: "Value", field: "Value", placeholder: "" };
/** The system's own store, by the names this system gives it and the key of its items. */
function systemStore() {
  const store = { value: "keychain:", placeholder: "github-token" };
  if (navigator.userAgent.includes("Mac")) return { ...store, label: "Keychain", field: "Keychain service" };
  if (navigator.userAgent.includes("Windows"))
    return { ...store, label: "Credential Manager", field: "Credential name" };
  return { ...store, label: "Keyring", field: "Keyring service" };
}
const ONEPASSWORD = {
  value: "op://",
  label: "1Password",
  field: "1Password reference",
  placeholder: "op://vault/item/field",
};

function SecretDialog({
  session,
  remote,
  changed,
  onSave,
  onClose,
}: Pick<Draft, "session" | "remote"> & {
  /** The secret to rename or give another value; null for a new one. */
  changed: SavedKey | null;
  onSave: (name: string, path: string) => void;
  onClose: () => void;
}) {
  const nameField = useRef<HTMLInputElement>(null);
  // Uncontrolled, as in `SecretRequestCard`: the value is never in React's state or in an attribute.
  const valueField = useRef<HTMLInputElement>(null);
  const [source, setSource] = useState(TYPED);
  const [nameError, setNameError] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  // Its `mode` is empty until 1Password is connected in Settings.
  const provider = useQuery({
    queryKey: ["secret-provider"],
    queryFn: () => invoke<{ mode: string; keychain: boolean }>("secret_provider", { request: { action: "read" } }),
    staleTime: 0,
  }).data;
  const sources = [TYPED, ...(provider?.keychain ? [systemStore()] : []), ...(provider?.mode ? [ONEPASSWORD] : [])];

  const save = async () => {
    if (busy || remote) return;
    const name = nameField.current!.value.trim();
    const typed = valueField.current!.value;
    // A keychain service may well be called what the message calls it.
    const problem = nameProblem(name, source === TYPED ? typed : "");
    setNameError(problem);
    setError("");
    if (problem) return nameField.current!.focus();
    if (!typed && !changed) {
      setError("Enter the " + source.field + ".");
      return valueField.current!.focus();
    }
    setBusy(true);
    try {
      let path = changed?.path ?? "";
      if (typed && source === TYPED) path = await secureKey(session, typed);
      else if (typed)
        path = await secureReference(session, name, typed.startsWith(source.value) ? typed : source.value + typed);
      onSave(name, path);
    } catch (reason) {
      setError(String(reason));
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && !busy) onClose();
      }}
    >
      <DialogPopup initialFocus={() => nameField.current}>
        <DialogHeader title={changed ? "Change secret" : "Add secret"} description={PRIVACY} />
        <DialogBody>
          <form
            autoComplete="off"
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              void save();
            }}
            onKeyDown={(event) => {
              if (event.key !== "Enter" || !(event.metaKey || event.ctrlKey)) return;
              event.preventDefault();
              void save();
            }}
          >
            <Input
              ref={nameField}
              label="Name"
              placeholder="API_TOKEN"
              defaultValue={changed?.name}
              disabled={busy}
              error={nameError}
              autoCapitalize="off"
              autoComplete="off"
              autoCorrect="off"
              spellCheck={false}
              onChange={() => setNameError("")}
            />
            {sources.length > 1 && (
              <SegmentedControlRoot
                className="self-start"
                label="Where the value comes from"
                options={sources}
                value={source.value}
                onValueChange={(value) => {
                  setSource(sources.find((each) => each.value === value)!);
                  setError("");
                }}
              >
                <SegmentedControlList />
              </SegmentedControlRoot>
            )}
            <SecretInput
              key={source.value}
              field={{
                name: "value",
                label: source.field,
                placeholder: changed && source === TYPED ? "Leave empty to keep the saved value" : source.placeholder,
                secret: source === TYPED,
                optional: !!changed,
              }}
              hideLabel={false}
              disabled={busy}
              invalid={!!error}
              describedBy="composer-secret-error"
              onInput={() => setError("")}
              node={(node) => {
                valueField.current = node;
              }}
            />
            {(remote || error) && (
              <p id="composer-secret-error" role="alert" className="text-xs text-danger">
                {remote
                  ? "This session runs on another computer, and its agent cannot read a file saved on this one."
                  : error}
              </p>
            )}
            <div className="flex justify-end gap-2">
              <Button type="button" variant="secondary" disabled={busy} onClick={onClose}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" disabled={busy || remote}>
                {busy ? "Saving…" : changed ? "Save" : "Add secret"}
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** The secrets a draft names, over the field. */
export function SecretsRow({ text, secrets }: { text: string; secrets: ComposerSecrets }) {
  const keys = useMemo(() => savedKeys(text), [text]);
  if (keys.length === 0) return null;
  return (
    <ul
      data-slot="composer-secrets"
      aria-label="Secrets"
      className="order-first flex min-w-0 basis-full flex-wrap gap-1 px-1 pb-1"
    >
      {keys.map((key) => (
        <li key={key.path} className="flex min-w-0">
          <span
            data-chip="secret"
            title={key.path}
            className="composer-chip inline-flex h-6 max-w-72 min-w-0 items-center gap-1 rounded-full border border-border px-2 align-middle text-xs text-secondary"
          >
            <Icon name="key-round" className="size-3.5 shrink-0" />
            <span className="min-w-0 truncate">{key.name}</span>
            <button
              type="button"
              aria-label={"Change secret " + key.name}
              title="Change secret"
              className={CHIP_ACTION}
              onClick={() => secrets.change(key)}
            >
              <Icon name="pencil" className="size-3" />
            </button>
            <button
              type="button"
              aria-label={"Remove secret " + key.name}
              title="Remove secret"
              className={"-me-1 " + CHIP_ACTION}
              onClick={() => secrets.remove(key)}
            >
              <Icon name="close" className="size-3" />
            </button>
          </span>
        </li>
      ))}
    </ul>
  );
}
