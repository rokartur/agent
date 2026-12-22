import { Button } from "@rokartur/ui/button";
import { Dialog, DialogHeader, DialogPopup, DialogBody } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { invoke } from "@tauri-apps/api/core";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import type { DeviceAccounts, DeviceAccountEdit, DeviceLogin, DeviceAccount } from "./bindings";
import { sessionAction } from "./ipc";
import { providerAuthCommand } from "./providers-ipc";
import type { TerminalCommand } from "./providers";
import { composing } from "./keys";

const Terminal = lazy(async () => ({ default: (await import("./provider-auth-terminal")).ProviderAuthTerminal }));
const load = (change: DeviceAccountEdit | null) => invoke<DeviceAccounts>("device_accounts", { change });
export type AccountMode = "/login" | "/logout" | "/usagefleet";

export function DeviceAccountButtons({ locked }: { locked: boolean }) {
  const [mode, open] = useState<AccountMode>();
  return (
    <div className="flex flex-wrap gap-2 px-3 sm:px-4">
      <Button size="sm" variant="secondary" disabled={locked} onClick={() => open("/login")}>
        Add CLI account
      </Button>
      <Button size="sm" variant="secondary" disabled={locked} onClick={() => open("/logout")}>
        Remove CLI account
      </Button>
      <Button size="sm" variant="secondary" disabled={locked} onClick={() => open("/usagefleet")}>
        UsageFleet
      </Button>
      {mode && <DeviceAccountDialog mode={mode} close={() => open(undefined)} />}
    </div>
  );
}

export default function DeviceAccountDialog({
  mode,
  session,
  close,
}: {
  mode: AccountMode;
  session?: string;
  close: () => void;
}) {
  const [view, setView] = useState<DeviceAccounts>();
  const [choice, choose] = useState<DeviceLogin>();
  const [account, pick] = useState<DeviceAccount>();
  const [terminal, setTerminal] = useState<TerminalCommand>();
  const [error, fail] = useState("");
  const [result, done] = useState("");
  const [busy, working] = useState(false);
  const [replace, confirm] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const saving = useRef(false);
  const login = mode === "/login";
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
  useEffect(() => {
    if (terminal) return;
    const frame = requestAnimationFrame(() => root.current?.querySelector<HTMLElement>("input,button")?.focus());
    return () => cancelAnimationFrame(frame);
  }, [view, terminal, choice, account, result]);
  const sync = async () => {
    if (!session) return;
    try {
      await sessionAction(session, "command", "/account --sync");
    } catch {
      fail("The session could not reload accounts. Reopen the session to use the changes.");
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
  const other = async () => {
    try {
      setTerminal(await providerAuthCommand("agent-serve", "", "login"));
    } catch (cause) {
      fail(String(cause));
    }
  };
  if (terminal)
    return (
      <Suspense fallback={null}>
        <Terminal
          command={terminal}
          onClose={() => {
            setTerminal(undefined);
            done("Sign-in closed. Check saved accounts with /account.");
            void sync();
          }}
        />
      </Suspense>
    );
  return (
    <Dialog
      open
      onOpenChange={(shown) => {
        if (!shown && !busy) close();
      }}
    >
      <DialogPopup className="w-[36rem] max-w-[94vw]">
        <DialogHeader title={mode} description="Agent CLI accounts on this device" />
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
                  Done
                </Button>
              </>
            ) : !view ? (
              !error && <p role="status">Reading accounts…</p>
            ) : choice || account ? (
              <form
                className="space-y-3"
                autoComplete="off"
                onChange={() => confirm(false)}
                onSubmit={(event) => {
                  event.preventDefault();
                  const data = new FormData(event.currentTarget);
                  const value = (key: string) => String(data.get(key) ?? "").trim();
                  if (choice) {
                    const name = value("name");
                    if (!replace && view.accounts.some((a) => a.provider === "usagefleet" && a.name === name)) {
                      confirm(true);
                      return;
                    }
                    void submit(
                      {
                        type: "login",
                        plugin: choice.plugin,
                        method: choice.name,
                        server: value("server"),
                        name,
                        token: value("token"),
                        replace,
                      },
                      "Saved UsageFleet account " + name + ".",
                    );
                  } else if (account)
                    void submit(
                      { type: "rotate", name: account.name, server: account.server, token: value("token") },
                      "Updated the token for " + account.name + ".",
                    );
                }}
              >
                {choice ? (
                  <>
                    <p>
                      {choice.name} · {choice.plugin}
                    </p>
                    <Input
                      required
                      label="UsageFleet server"
                      name="server"
                      defaultValue={choice.url}
                      autoComplete="off"
                      spellCheck={false}
                    />
                    <Input
                      required
                      label="Account name"
                      name="name"
                      defaultValue="usagefleet"
                      autoComplete="off"
                      spellCheck={false}
                    />
                  </>
                ) : (
                  <p>
                    {account?.name} · {account?.server}
                  </p>
                )}
                <Input
                  required
                  label="UsageFleet device token"
                  name="token"
                  type="password"
                  autoComplete="new-password"
                  spellCheck={false}
                />
                {replace && <p role="alert">This account already exists. Press Enter again to replace it.</p>}
                <Button type="submit" disabled={busy}>
                  {replace ? "Replace account" : choice ? "Save account" : "Update token"}
                </Button>
              </form>
            ) : login ? (
              <>
                <h3>Account (subscription)</h3>
                {view.methods.map((method, index) => (
                  <Button data-login-option="" variant="secondary" key={index} onClick={() => choose(method)}>
                    {method.name} · {method.plugin}
                  </Button>
                ))}
                <Button data-login-option="" variant="secondary" onClick={() => void other()}>
                  Other subscriptions and API keys
                </Button>
                <p className="text-secondary">For browser sign-in, Ctrl+Y copies the login address from the CLI.</p>
              </>
            ) : (
              <>
                <p>
                  {logout
                    ? "Press Enter to remove the selected account. Esc cancels."
                    : "Choose a saved pool to replace its device token. The active model stays the same."}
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
                          "Removed " + item.name + ".",
                        );
                      else pick(item);
                    }}
                  >
                    {item.provider} · {item.name}
                    {!logout && " · ••••••••"}
                  </Button>
                ))}
                {!rows.length && (
                  <p>{logout ? "No saved accounts." : "No saved UsageFleet pools. Use /login to add one."}</p>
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
