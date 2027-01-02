import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { invoke } from "@tauri-apps/api/core";
import { useState, useRef, type ClipboardEvent } from "react";
import { DialogFooter } from "./dialog-footer";
import { useTranslation } from "./internationalization";
import { savedKey, splitKeys, type PastedKey } from "./pasted-keys";
import { fillSecretRequest } from "./secret-request";
import { addedSecret } from "./unsent-secrets";

export function usePastedKeys(session: string, insert: (text: string) => void) {
  const t = useTranslation();
  const [pending, setPending] = useState<PastedKey[]>([]);
  const [revealed, reveal] = useState<PastedKey | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, fail] = useState("");
  const [confirm, ask] = useState(false);
  const current = useRef(session);
  current.current = session;
  const paste = (event: ClipboardEvent) => {
    if (
      event.defaultPrevented ||
      !(event.target instanceof HTMLTextAreaElement) ||
      event.target.name !== "message" ||
      event.clipboardData.files.length
    )
      return;
    const { keys, plain } = splitKeys(event.clipboardData.getData("text/plain"));
    if (!keys.length) return;
    event.preventDefault();
    event.stopPropagation();
    // The agent asked for a key: a lone one goes to its card, which the user still has to save.
    if (keys.length === 1 && !plain.trim() && fillSecretRequest(session, keys[0]!.value)) return;
    if (plain.trim()) insert(plain);
    setPending(keys);
    reveal(null);
    ask(false);
    fail("");
  };
  const clear = () => {
    setPending([]);
    reveal(null);
    ask(false);
    fail("");
  };
  const secure = async (keys: PastedKey[]) => {
    if (busy) return;
    if (keys.some((key) => !/^[A-Za-z_]\w{0,63}$/.test(key.name))) {
      fail("Use a variable name with up to 64 letters, numbers or underscores. Start with a letter or underscore.");
      return;
    }
    setBusy(true);
    fail("");
    reveal(null);
    try {
      for (const key of keys) {
        const path = await invoke<string>("secure_pasted_key", new TextEncoder().encode(key.value), {
          headers: { "agent-session": session },
        });
        if (current.current !== session) return;
        addedSecret(path);
        insert(savedKey(key.name, path) + "\n");
        setPending((old) => old.filter((item) => item !== key));
      }
    } catch {
      fail("Could not save this key privately. Secure it on the computer running the agent.");
    } finally {
      setBusy(false);
    }
  };
  return {
    paste,
    dialog: pending.length > 0 && (
      <Dialog
        open
        onOpenChange={(open) => {
          if (!open && !busy) clear();
        }}
      >
        <DialogPopup data-no-default={pending.length > 1 || undefined}>
          <DialogHeader
            title={confirm ? t("Paste unprotected keys?") : t("Secure pasted keys")}
            description={
              confirm
                ? t("Anyone who can read the message or its history can see these values.")
                : t(
                    "Save each key in a private file on this computer for about 24 hours. Only the file reference goes into your message.",
                  )
            }
          />
          <DialogBody>
            {!confirm && (
              <div className="flex max-h-[45vh] flex-col gap-2 overflow-auto">
                {pending.map((key, index) => (
                  <div key={index} className="flex flex-wrap items-center gap-2 rounded-panel border p-2 text-xs">
                    <div className="min-w-40 flex-1">
                      <Input
                        label={t("Key name")}
                        hideLabel
                        disabled={busy}
                        value={key.name}
                        maxLength={64}
                        onChange={(event) => {
                          const name = event.target.value;
                          reveal(null);
                          setPending((old) => old.map((k) => (k === key ? { ...key, name } : k)));
                        }}
                      />
                    </div>
                    <Button
                      type="button"
                      disabled={busy}
                      variant="secondary"
                      onClick={() => reveal(revealed === key ? null : key)}
                    >
                      {revealed === key ? t("Hide") : t("Preview")}
                    </Button>
                    <Button
                      type="button"
                      variant={pending.length > 1 ? "secondary" : "primary"}
                      disabled={busy}
                      onClick={() => void secure([key])}
                    >
                      {t("Secure key")}
                    </Button>
                    {revealed === key && <code className="w-full break-all">{key.value}</code>}
                  </div>
                ))}
              </div>
            )}
            {error && <p role="alert">{t(error)}</p>}
            <DialogFooter>
              <Button type="button" disabled={busy} variant="secondary" onClick={confirm ? () => ask(false) : clear}>
                {confirm ? t("Back") : t("Discard")}
              </Button>
              <Button
                type="button"
                disabled={busy}
                variant="secondary"
                onClick={() => {
                  if (!confirm) {
                    reveal(null);
                    ask(true);
                    return;
                  }
                  insert(pending.map((k) => k.original).join("\n"));
                  clear();
                }}
              >
                {confirm ? t("Paste unprotected") : t("Paste as is")}
              </Button>
              {!confirm && pending.length > 1 && (
                <Button type="button" disabled={busy} onClick={() => void secure(pending)}>
                  {t("Secure all")}
                </Button>
              )}
            </DialogFooter>
          </DialogBody>
        </DialogPopup>
      </Dialog>
    ),
  };
}
