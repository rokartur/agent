// The pieces the forge views share: an action that may ask for confirmation first, the bar that asks, a field with
// its button, and text someone else wrote, of which only web links open.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Markdown } from "@rokartur/ui/markdown";
import { useCallback, useEffect, useRef, useState } from "react";
import { ChoiceSelect } from "./choice-select";
import type { ForgeConfirm } from "./forge-ipc";
import { isWeb } from "./forge-model";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";

type Asked = { done: boolean; confirm: ForgeConfirm | null; message: string; posted?: number };
type Call<T extends Asked> = (token?: string) => Promise<T>;

export type Confirmed = {
  busy: boolean;
  error: string;
  /** What the last action said it did. */
  message: string;
  /** The question Rust asked; nothing was done yet. */
  ask: ForgeConfirm | null;
  /**
   * Runs `call`; when Rust asks first, the bar shows and `confirm` runs it again with the token. One that is `sure` was
   * confirmed on the page already, so the question is answered with yes.
   */
  run: <T extends Asked>(call: Call<T>, after?: (outcome: T) => void | Promise<void>, sure?: boolean) => Promise<void>;
  confirm: () => Promise<void>;
  cancel: () => void;
};

/** One action at a time: its busy state, its error or message, and the confirmation Rust asked for. */
export function useConfirmed(): Confirmed {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [ask, setAsk] = useState<ForgeConfirm | null>(null);
  const pending = useRef<{
    call: Call<Asked>;
    after?: (outcome: Asked) => void | Promise<void>;
    sure?: boolean;
  } | null>(null);
  const perform = useCallback(async (token?: string) => {
    const waiting = pending.current;
    if (!waiting) return;
    setBusy(true);
    setError("");
    try {
      let outcome = await waiting.call(token);
      if (outcome.confirm && waiting.sure) outcome = await waiting.call(outcome.confirm.token);
      if (outcome.confirm) {
        setAsk(outcome.confirm);
      } else {
        pending.current = null;
        setAsk(null);
        // What the host took only in part is still to be finished, so it reads as the failure it is.
        if (outcome.posted) setError(outcome.message);
        else setMessage(outcome.message);
        await waiting.after?.(outcome);
      }
    } catch (failure) {
      pending.current = null;
      setAsk(null);
      setMessage("");
      setError(String(failure));
    }
    setBusy(false);
  }, []);
  const run = useCallback(
    async <T extends Asked>(call: Call<T>, after?: (outcome: T) => void | Promise<void>, sure?: boolean) => {
      pending.current = { call, after: after as (outcome: Asked) => void | Promise<void>, sure };
      setMessage("");
      await perform();
    },
    [perform],
  );
  const cancel = useCallback(() => {
    pending.current = null;
    setAsk(null);
  }, []);
  return { busy, error, message, ask, run, confirm: () => perform(ask?.token), cancel };
}

/** The question an action asks before it merges, closes, deletes or publishes. Escape cancels. */
export function ConfirmBar({ state }: { state: Confirmed }) {
  const t = useTranslation();
  const { ask, cancel } = state;
  useEffect(() => {
    if (!ask) return;
    const key = (event: KeyboardEvent) => {
      if (event.key === "Escape") cancel();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [ask, cancel]);
  return (
    <>
      {state.error && (
        <p role="alert" className="text-sm whitespace-pre-wrap text-danger">
          {state.error}
        </p>
      )}
      {state.message && !ask && (
        <p role="status" aria-label="Result" className="text-sm text-secondary">
          {state.message}
        </p>
      )}
      {ask && (
        <div
          role="alertdialog"
          data-takes-escape
          aria-label={ask.title}
          className="flex flex-wrap items-center gap-2 rounded-md border border-border p-2"
        >
          <span className="flex min-w-0 flex-1 flex-col">
            <span className="text-sm font-medium">{ask.title}</span>
            <span className="text-xs wrap-anywhere whitespace-pre-wrap text-secondary">{ask.detail}</span>
          </span>
          <Button variant="primary" disabled={state.busy} onClick={() => void state.confirm()}>
            {t("Confirm")}
          </Button>
          <Button variant="ghost" onClick={cancel}>
            {t("Cancel")}
          </Button>
        </div>
      )}
    </>
  );
}

/**
 * A field whose text goes through `send` on its button. It empties once `send` says it was taken, unless it started
 * with `initial`; a send that failed leaves the text to try again.
 */
export function Field({
  label,
  initial = "",
  action,
  busy,
  send,
}: {
  label: string;
  initial?: string;
  action: string;
  busy: boolean;
  send: (text: string, taken: () => void) => void | Promise<void>;
}) {
  const [text, setText] = useState(initial);
  useEffect(() => setText(initial), [initial]);
  return (
    <div className="flex gap-2">
      <Input label={label} value={text} onChange={(event) => setText(event.target.value)} className="flex-1" />
      <Button
        variant="secondary"
        disabled={busy || !text.trim()}
        onClick={() => {
          const sent = text;
          void send(text.trim(), () => {
            if (!initial) setText((now) => (now === sent ? "" : now));
          });
        }}
      >
        {action}
      </Button>
    </div>
  );
}

/** A pull request's or issue's text, which anyone can write on a public repository: only its web links open. */
export function Body({ session, text }: { session: string; text: string }) {
  if (!text) return null;
  const click = (event: React.MouseEvent) => {
    const link = (event.target as HTMLElement).closest("a[href]");
    if (!link) return;
    event.preventDefault();
    const href = link.getAttribute("href")!;
    if (isWeb(href)) void openLink(session, href);
  };
  return (
    <div onClick={click} className="text-sm">
      <Markdown text={text} smooth={false} />
    </div>
  );
}

export function KindTab({ label, selected, onSelect }: { label: string; selected: boolean; onSelect: () => void }) {
  return (
    <button
      role="tab"
      aria-selected={selected}
      onClick={onSelect}
      className="rounded-md px-2 py-1 text-sm text-secondary aria-selected:bg-surface-muted aria-selected:text-foreground"
    >
      {label}
    </button>
  );
}

/** A select of the page's filters. */
export function Pick({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: string;
  options: (string | [value: string, label: string])[];
  onChange: (value: string) => void;
}) {
  const t = useTranslation();
  return (
    <ChoiceSelect
      label={label}
      value={value}
      options={options.map((option) =>
        typeof option === "string" ? { value: option, label: option } : { value: option[0], label: t(option[1]) },
      )}
      onChange={onChange}
    />
  );
}
