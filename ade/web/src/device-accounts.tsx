import { Button } from "@rokartur/ui/button";
import { Dialog, DialogHeader, DialogPopup, DialogBody } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import AddProviderDialog from "./add-provider-dialog";
import type { DeviceAccounts, DeviceAccountEdit, DeviceAccount } from "./bindings";
import { useTranslation } from "./internationalization";
import { sessionAction } from "./ipc";
import { composing } from "./keys";

const load = (change: DeviceAccountEdit | null) => invoke<DeviceAccounts>("device_accounts", { change });
export type AccountMode = "/login" | "/logout" | "/usagefleet";

type Props = { mode: AccountMode; session?: string; close: () => void };

/** What an account command of a thread opens. */
export default function DeviceAccountDialog({ mode, session, close }: Props) {
  if (mode === "/login") return <AddProviderDialog session={session} close={close} />;
  return <SavedAccounts mode={mode} session={session} close={close} />;
}

/** Removes an account, or gives a UsageFleet pool a new token. */
function SavedAccounts({ mode, session, close }: Props) {
  const t = useTranslation();
  const [view, setView] = useState<DeviceAccounts>();
  const [account, pick] = useState<DeviceAccount>();
  const [error, fail] = useState("");
  const [result, done] = useState("");
  const [busy, working] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const saving = useRef(false);
  const logout = mode === "/logout";
  const rows = view?.accounts.filter((a) => logout || a.pool) ?? [];
  useEffect(() => {
    let live = true;
    void load(null).then(
      (value) => {
        if (live) setView(value);
      },
      (cause) => {
        if (live) fail(String(cause));
      },
    );
    return () => {
      live = false;
    };
  }, []);
  const first = () => root.current?.querySelector<HTMLElement>("input,button") ?? null;
  // Before the step is painted, never a frame later: a token typed on a slow computer would land in the server's field.
  useLayoutEffect(() => {
    first()?.focus();
    // "Done" takes the focus only once the session has the accounts.
  }, [view, account, result, result !== "" && busy]);
  const sync = async () => {
    if (!session) return;
    try {
      await sessionAction(session, "command", "/account --sync");
    } catch {
      fail(t("The thread could not reload accounts. Reopen the thread to use the changes."));
    }
  };
  const submit = async (change: DeviceAccountEdit, message: string) => {
    if (saving.current) return;
    saving.current = true;
    working(true);
    fail("");
    try {
      await load(change);
      done(message);
      await sync();
    } catch (cause) {
      fail(String(cause));
    } finally {
      saving.current = false;
      working(false);
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(shown) => {
        if (!shown && !busy) close();
      }}
    >
      <DialogPopup initialFocus={first} className="w-[36rem] max-w-[94vw]">
        <DialogHeader title={mode} description={t("Agent accounts on this device")} />
        <DialogBody>
          <div
            ref={root}
            className="flex flex-col gap-3 text-sm"
            onKeyDown={(event) => {
              if (
                composing(event.nativeEvent) ||
                event.metaKey ||
                event.ctrlKey ||
                event.altKey ||
                !["ArrowUp", "ArrowDown"].includes(event.key)
              )
                return;
              const items = [...event.currentTarget.querySelectorAll<HTMLButtonElement>("[data-login-option]")];
              const at = items.findIndex((el) => el === event.target);
              if (at < 0) return;
              event.preventDefault();
              items[Math.max(0, Math.min(items.length - 1, at + (event.key === "ArrowUp" ? -1 : 1)))]?.focus();
            }}
          >
            {result ? (
              <>
                <p role="status">{result}</p>
                <Button onClick={close} disabled={busy}>
                  {t("Done")}
                </Button>
              </>
            ) : !view ? (
              !error && <p role="status">{t("Reading accounts…")}</p>
            ) : account ? (
              <form
                className="space-y-3"
                autoComplete="off"
                onSubmit={(event) => {
                  event.preventDefault();
                  const data = new FormData(event.currentTarget);
                  const token = String(data.get("token") ?? "").trim();
                  void submit(
                    { type: "rotate", name: account.name, server: account.server, token },
                    t("Updated the token for {name}.", { name: account.name }),
                  );
                }}
              >
                <p>
                  {account.name} · {account.server}
                </p>
                <Input
                  required
                  label={t("UsageFleet device token")}
                  name="token"
                  type="password"
                  autoComplete="new-password"
                  spellCheck={false}
                />
                <Button type="submit" disabled={busy}>
                  {t("Update token")}
                </Button>
              </form>
            ) : (
              <>
                <p>
                  {logout
                    ? t("Press Enter to remove the selected account. Esc cancels.")
                    : t("Choose a saved pool to replace its device token. The active model stays the same.")}
                </p>
                {rows.map((item) => (
                  <Button
                    data-login-option=""
                    variant="secondary"
                    key={JSON.stringify([item.provider, item.name])}
                    disabled={busy}
                    onClick={() => {
                      if (logout)
                        void submit(
                          { type: "remove", provider: item.provider, name: item.name },
                          t("Removed {name}.", { name: item.name }),
                        );
                      else pick(item);
                    }}
                  >
                    {item.provider} · {item.name}
                    {!logout && " · ••••••••"}
                  </Button>
                ))}
                {!rows.length && (
                  <p>{logout ? t("No saved accounts.") : t("No saved UsageFleet pools. Use /login to add one.")}</p>
                )}
              </>
            )}
            {error && <p role="alert">{error}</p>}
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
