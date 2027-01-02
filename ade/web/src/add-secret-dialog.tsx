// "Add secret" of the composer's add menu and of `/secret`, after T3 Code's `AddSecretDialog.tsx`: the value goes to a
// private file of `pasted_keys.rs` at once, and the draft gets only its name and path, which the composer draws as a chip.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { insertText } from "@rokartur/ui/prompt-input";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useId, useLayoutEffect, useRef, useState, type ClipboardEvent } from "react";
import { ChoiceSelect } from "./choice-select";
import { applyEdit } from "./composer-editor";
import type { Chip } from "./composer-mentions";
import { savedSecrets } from "./composer-tokens";
import { DialogFooter } from "./dialog-footer";
import { msg, useTranslation } from "./internationalization";
import { savedKey } from "./pasted-keys";
import { looksLikeSecret, nameProblem, pastedSecret, type NameProblem } from "./secret-name";
import { SecretInput } from "./secret-request-card";
import { addedSecret, forgetSecret } from "./unsent-secrets";

type Source = "value" | "keychain" | "onepassword";
type Entry = { name: string; source: Source; value: string };
type Field = "name" | "value";

const secretSources = () => invoke<{ keychain: boolean; onepassword: boolean }>("secret_sources");

const save = (session: string, { source, value }: Entry) =>
  source === "value"
    ? invoke<string>("secure_pasted_key", new TextEncoder().encode(value), { headers: { "agent-session": session } })
    : invoke<string>("secure_stored_secret", { session, source, name: value.trim() });

const NAME_PROBLEMS: Record<NameProblem, string> = {
  secret: msg("This looks like a secret. Put it in the Value field and name it here, for example API_KEY."),
  invalid: msg("Use letters, digits and underscores, starting with a letter or underscore."),
  taken: msg("This message already has a key with that name."),
};

const VALUES: Record<Source, { label: string; placeholder: string; missing: string }> = {
  value: { label: msg("Value"), placeholder: msg("Paste the secret"), missing: msg("Paste the secret first.") },
  keychain: {
    label: msg("Keychain item"),
    placeholder: msg("Name of the item"),
    missing: msg("Enter the name of a keychain item."),
  },
  onepassword: {
    label: msg("1Password reference"),
    placeholder: "op://vault/item/field",
    missing: msg("Enter a 1Password reference."),
  },
};

/** The secrets of one composer: `add` opens the dialog, `change` opens it for a chip, `remove` clears an unsent one. */
export function useAddSecret(
  session: string,
  messageField: () => HTMLTextAreaElement | null,
  withField: (then: (field: HTMLTextAreaElement) => void) => void,
  report: (error: unknown) => void,
) {
  const [open, setOpen] = useState<{ was: Chip | null; taken: string[] } | null>(null);
  const current = useRef(session);
  current.current = session;
  const show = (was: Chip | null) =>
    setOpen({
      was,
      taken: savedSecrets(messageField()?.value ?? "")
        .filter((secret) => secret.path !== was?.value)
        .map((secret) => secret.name),
    });
  const write = (name: string, path: string, was: Chip | null) =>
    withField((field) => {
      const text = savedKey(name, path);
      const old = was && savedSecrets(field.value).find((secret) => secret.path === was.value);
      if (old) {
        const caret = old.start + text.length;
        const next = field.value.slice(0, old.start) + text + field.value.slice(old.end);
        applyEdit(field, { text: next, start: caret, end: caret });
        return;
      }
      const start = field.selectionStart;
      const gap = start && !/\s/u.test(field.value[start - 1]!) ? " " : "";
      const space = /\s/u.test(field.value[field.selectionEnd] ?? "") ? "" : " ";
      insertText(field, gap + text + space, start, field.selectionEnd);
    });
  const take = async (entry: Entry) => {
    const was = open?.was ?? null;
    const path = was && !entry.value ? was.value : await save(session, entry);
    if (path !== was?.value) addedSecret(path);
    // The dialog's thread is gone from this composer: its secret must not land in another one's draft.
    if (current.current !== session) return void forgetSecret(path).catch(report);
    write(entry.name, path, was);
    if (was && path !== was.value) void forgetSecret(was.value).catch(report);
  };
  return {
    add: () => show(null),
    change: show,
    remove: (chip: Chip) => void forgetSecret(chip.value).catch(report),
    dialog: open && (
      <AddSecretDialog {...open} onSave={take} onClose={() => setOpen(null)} onClosedFocus={messageField} />
    ),
  };
}

function AddSecretDialog({
  was,
  taken,
  onSave,
  onClose,
  onClosedFocus,
}: {
  was: Chip | null;
  taken: readonly string[];
  onSave: (entry: Entry) => Promise<void>;
  onClose: () => void;
  onClosedFocus: () => HTMLElement | null;
}) {
  const t = useTranslation();
  const [busy, setBusy] = useState(false);
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogPopup
        className="w-[28rem] max-w-[94vw]"
        initialFocus={() => document.querySelector<HTMLInputElement>("[data-secret-form] input")}
        finalFocus={onClosedFocus}
      >
        <DialogHeader
          title={was ? t("Change a secret") : t("Add a secret")}
          description={t("Kept out of chat, in a private file this agent's commands can read for 24 hours")}
        />
        <DialogBody>
          <SecretForm was={was} taken={taken} busy={busy} onBusy={setBusy} onSave={onSave} onClose={onClose} />
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** The fields are uncontrolled, as in `SecretRequestCard`: React would write a typed value into the page. */
function SecretForm({
  was,
  taken,
  busy,
  onBusy,
  onSave,
  onClose,
}: {
  was: Chip | null;
  taken: readonly string[];
  busy: boolean;
  onBusy: (busy: boolean) => void;
  onSave: (entry: Entry) => Promise<void>;
  onClose: () => void;
}) {
  const t = useTranslation();
  const id = useId();
  const name = useRef<HTMLInputElement>(null);
  const value = useRef<HTMLInputElement>(null);
  const [source, setSource] = useState<Source>("value");
  const [problem, setProblem] = useState<{ field: Field; text: string } | null>(null);
  const { data } = useQuery({ queryKey: ["secret-sources"], queryFn: secretSources, staleTime: 30_000, retry: false });
  const sources = [
    { value: "value" as const, label: t("Value") },
    ...(data?.keychain ? [{ value: "keychain" as const, label: t("Keychain") }] : []),
    ...(data?.onepassword ? [{ value: "onepassword" as const, label: "1Password" }] : []),
  ];
  useLayoutEffect(() => {
    if (was) name.current!.value = was.label;
  }, [was]);

  const fail = (field: Field, text: string) => {
    setProblem({ field, text });
    (field === "name" ? name : value).current?.focus();
  };
  const submit = async () => {
    if (busy) return;
    const called = name.current!.value.trim();
    const given = value.current!.value;
    const wrong = nameProblem(called, given, taken);
    if (wrong) return fail("name", t(NAME_PROBLEMS[wrong]));
    if (!given.trim() && !(was && source === "value")) return fail("value", t(VALUES[source].missing));
    onBusy(true);
    setProblem(null);
    try {
      await onSave({ name: called, source, value: given });
      onClose();
    } catch (reason) {
      const said = String(reason);
      fail("value", given && said.includes(given) ? t("The value was not saved.") : t(said));
    } finally {
      onBusy(false);
    }
  };
  const pasteValue = (event: ClipboardEvent) => {
    const text = event.clipboardData.getData("text/plain");
    if (source !== "value" || !text) return;
    // The field would join the lines of a PEM key into one that no longer works.
    if (/[\r\n]/u.test(text.trim())) {
      event.preventDefault();
      return fail("value", t("Only a secret of one line can be added here."));
    }
    const pasted = pastedSecret(text);
    if (!pasted || value.current!.value || name.current!.value) return;
    event.preventDefault();
    value.current!.value = pasted.value;
    name.current!.value = pasted.name;
    setProblem(null);
  };
  const pasteName = (event: ClipboardEvent) => {
    if (!looksLikeSecret(event.clipboardData.getData("text/plain"))) return;
    event.preventDefault();
    fail("name", t(NAME_PROBLEMS.secret));
  };
  const input = (field: Field, label: string, placeholder: string, secret: boolean, node: typeof name) => (
    <div onPaste={field === "name" ? pasteName : pasteValue}>
      <SecretInput
        key={field === "value" ? source : field}
        field={{ name: field, label, placeholder, secret, optional: false }}
        hideLabel={false}
        prefix=""
        disabled={busy}
        invalid={problem?.field === field}
        describedBy={problem?.field === field ? `${id}-problem` : ""}
        onInput={() => setProblem(null)}
        node={(input) => {
          node.current = input;
        }}
      />
      {problem?.field === field && (
        <p id={`${id}-problem`} role="alert" className="px-1 pt-1 text-xs text-danger wrap-anywhere">
          {problem.text}
        </p>
      )}
    </div>
  );
  const shown = VALUES[source];
  return (
    <form
      data-secret-form=""
      autoComplete="off"
      className="flex flex-col gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        // The composer's own form is an ancestor in React's tree, not in the page's.
        event.stopPropagation();
        void submit();
      }}
      onKeyDown={(event) => {
        if (event.key !== "Enter" || !(event.metaKey || event.ctrlKey)) return;
        event.preventDefault();
        event.stopPropagation();
        void submit();
      }}
    >
      {sources.length > 1 && (
        <ChoiceSelect
          label={t("Secret source")}
          value={source}
          options={sources}
          disabled={busy}
          small
          className="self-start"
          onChange={(next) => {
            setSource(next);
            setProblem(null);
          }}
        />
      )}
      {input(
        "value",
        t(shown.label),
        was && source === "value" ? t("Keep the saved value") : t(shown.placeholder),
        source === "value",
        value,
      )}
      {input("name", t("Name"), "API_KEY", false, name)}
      <DialogFooter>
        <Button type="button" variant="secondary" disabled={busy} onClick={onClose}>
          {t("Cancel")}
        </Button>
        <Button type="submit" variant="primary" disabled={busy}>
          {busy ? t("Saving…") : was ? t("Save") : t("Add to message")}
        </Button>
      </DialogFooter>
    </form>
  );
}
