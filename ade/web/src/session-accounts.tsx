import { Dialog, DialogHeader, DialogBody, DialogPopup } from "@rokartur/ui/dialog";
import { SearchField } from "@rokartur/ui/search-field";
import { useRef, useState } from "react";
import { flushSync } from "react-dom";
import { msg, useTranslation } from "./internationalization";
import { sessionAction, type SessionReply } from "./ipc";
import { composing } from "./keys";
import { cliAccounts } from "./providers";

export function SessionAccounts({
  session,
  reply,
  run,
  pending,
  error,
  close,
  labels,
}: {
  session: string;
  reply: SessionReply;
  run: (command: string) => void;
  pending: boolean;
  error: string;
  close: () => void;
  labels: Map<string, string>;
}) {
  const t = useTranslation();
  const [accounts, update] = useState(reply);
  const [query, filter] = useState("");
  const [index, select] = useState(0);
  const [busy, working] = useState(false);
  const [status, announce] = useState("");
  const [failure, fail] = useState("");
  const list = useRef<HTMLDivElement>(null);
  const rows = (data: SessionReply) =>
    cliAccounts(data).filter((account) =>
      [account.provider, account.name, labels.get(account.command)]
        .join(" ")
        .toLowerCase()
        .includes(query.toLowerCase()),
    );
  const visible = rows(accounts);
  const row = visible[index];
  const focus = (at: number) => {
    select(at);
    list.current?.querySelectorAll("button")[at]?.focus();
  };
  const change = async (action: string) => {
    if (!row || busy || pending) return;
    working(true);
    fail("");
    announce("");
    try {
      const refresh = action === "--refresh";
      if (refresh) await sessionAction(session, "command", "/account --refresh");
      const result = await sessionAction(
        session,
        "command",
        refresh ? "/account" : "/account " + action + " " + JSON.stringify([row.provider, row.name]),
      );
      const next = Math.max(
        0,
        rows(result).findIndex((item) => item.command === row.command),
      );
      // The rows must have moved before one is focused: a moved button loses the focus. And by the time the reply is
      // read out, the panel takes keys again.
      flushSync(() => {
        update(result);
        select(next);
        working(false);
        announce(refresh ? msg("Account usage refreshed.") : msg("Account priority saved."));
      });
      focus(next);
    } catch (cause) {
      fail(String(cause));
    } finally {
      working(false);
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(shown) => {
        if (!shown) close();
      }}
    >
      <DialogPopup size="lg" initialFocus={() => list.current?.querySelector("button") ?? null}>
        <DialogHeader
          title="/account"
          description={t("Enter selects for this thread. Shift+↑ and Shift+↓ change priority. Tab refreshes usage.")}
        />
        <DialogBody>
          <div
            className="space-y-2"
            onKeyDown={(event) => {
              if (composing(event.nativeEvent) || event.ctrlKey || event.metaKey || event.altKey) return;
              if (!["ArrowUp", "ArrowDown", "Tab", "Enter"].includes(event.key)) return;
              if (event.key === "Tab" && event.shiftKey) return;
              if (
                event.key === "Enter" &&
                event.target instanceof HTMLButtonElement &&
                !list.current?.contains(event.target)
              )
                return;
              event.preventDefault();
              event.stopPropagation();
              if (!row || pending || busy) return;
              if (event.key === "Enter") {
                if (!event.repeat) run(row.command);
                return;
              }
              if (event.key === "Tab") {
                if (!event.repeat) void change("--refresh");
                return;
              }
              const up = event.key === "ArrowUp";
              if (event.shiftKey) void change(up ? "--up" : "--down");
              else focus(Math.max(0, Math.min(visible.length - 1, index + (up ? -1 : 1))));
            }}
          >
            <SearchField
              label={t("Filter accounts")}
              hideLabel
              placeholder={t("Filter accounts")}
              value={query}
              onValueChange={(value) => {
                filter(value);
                select(0);
              }}
            />
            <div ref={list} className="max-h-[42vh] overflow-auto">
              {visible.map((account, i) => (
                <button
                  key={account.command}
                  tabIndex={i === index ? 0 : -1}
                  className="block w-full rounded-md p-2 text-start text-sm [--focus-outline-offset:-2px] hover:bg-hover focus-visible:bg-selected active:bg-surface-pressed"
                  onFocus={() => select(i)}
                  onClick={() => {
                    if (!busy && !pending) run(account.command);
                  }}
                >
                  {accounts.choices.find((c) => c.command === account.command)?.label} {labels.get(account.command)}
                </button>
              ))}
              {!visible.length && <p>{t("No matching accounts.")}</p>}
            </div>
            <p role="status">{busy ? t("Updating accounts…") : t(status)}</p>
            {(failure || error) && <p role="alert">{failure || error}</p>}
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
