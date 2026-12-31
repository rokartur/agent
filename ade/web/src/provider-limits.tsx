// The banner over a session's composer once its account's usage limit is reached: which window, when it resets, and
// what the failover offers. In `auto` mode the window makes that switch itself, once a limit, after the turn ends. It
// sends the stopped prompt once more by itself only when its turn did nothing that could happen twice and no new draft
// waits; otherwise it asks here first. That send goes past the composer, so the draft there stays as it is, and a send
// that fails says why and is never retried. The banner reads only this session's records and the limits the window saw.
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Button } from "@rokartur/ui/button";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { ActivityPill } from "./activity-pill";
import { ChatGptUsageButton } from "./chatgpt-plan";
import { useTranslation } from "./internationalization";
import { sendPrompt, switchAgent } from "./ipc";
import { LimitRecovery } from "./limit-recovery";
import { LimitBars } from "./provider-detail";
import {
  accountLabel,
  bannerShows,
  confirmLines,
  failureText,
  formatReset,
  listedActions,
  outcomeText,
  promptLine,
  resendFailed,
  suggestionText,
  type Resend,
  type SessionLimits,
} from "./providers";
import { sessionFailover, sessionLimits, sessionSwitchAccount } from "./providers-ipc";

/** The limits record at which each session's banner was dismissed, while the app runs: a later one shows it again. */
const dismissed = new Map<string, number>();

/** The prompt a limit stopped, while the user decides whether it goes once more, or after it could not go. */
type Stopped = { resend: Resend; failed: string };

/** Sends `prompt` to `session` once, past the composer; `failed` hears why it could not go. Nothing retries it. */
function sendOnce(session: string, prompt: Resend, failed: (text: string) => void) {
  void sendPrompt(session, prompt.text, prompt.attachments).catch((failure: unknown) => failed(resendFailed(failure)));
}

/** The banner of `session`. */
export function UsageLimitBanner({
  session,
  running,
  revision,
}: {
  session: string;
  /** A turn runs: a switch waits for its end. */
  running: boolean;
  /** Changes when a limits record or the end of a turn comes, so the banner reads the limits again. */
  revision: number;
}) {
  const client = useQueryClient();
  const query = useQuery({
    queryKey: ["session-limits", session, revision, running],
    queryFn: () => sessionLimits(session),
    placeholderData: keepPreviousData,
    retry: false,
  });
  const limits = query.data?.session === session ? query.data : undefined;
  const [note, setNote] = useState<{ text: string; revision: number } | null>(null);
  const [stopped, setStopped] = useState<Stopped | null>(null);
  const [busy, setBusy] = useState(false);
  const [, setHidden] = useState(0);
  const acted = useRef(0);
  const sent = useRef<Resend | null>(null);
  // A turn that starts settles the question: the user sent something else.
  if (running && stopped && !stopped.failed) setStopped(null);

  // `auto`: the failover acts on each limits record once, after the turn; the window refuses a second time as well.
  useEffect(() => {
    if (!limits?.limits?.reached || limits.policy.mode !== "auto" || running || limits.running) return;
    if (acted.current === limits.seq) return;
    acted.current = limits.seq;
    void sessionFailover(session, limits.seq).then(
      (outcome) => {
        setNote({ text: outcomeText(outcome), revision });
        if (outcome.confirm) setStopped({ resend: outcome.confirm, failed: "" });
        const prompt = outcome.resend;
        if (prompt) {
          sendOnce(session, prompt, (failed) => {
            setNote({ text: outcomeText({ ...outcome, resend: null }), revision });
            setStopped({ resend: prompt, failed });
          });
        }
        void client.invalidateQueries({ queryKey: ["session-limits"] });
      },
      (failure: unknown) => setNote({ text: failureText(failure), revision }),
    );
  }, [client, limits, revision, running, session]);

  const act = async (work: () => Promise<unknown>, done: string) => {
    setBusy(true);
    try {
      await work();
      setNote({ text: done, revision });
    } catch (failure) {
      setNote({ text: failureText(failure), revision });
    } finally {
      setBusy(false);
    }
    void client.invalidateQueries({ queryKey: ["session-limits"] });
  };
  /** The user confirmed it: the stopped prompt goes once more, once. */
  const sendAgain = (prompt: Resend) => {
    if (sent.current === prompt) return;
    sent.current = prompt;
    setStopped(null);
    sendOnce(session, prompt, (failed) => setStopped({ resend: prompt, failed }));
  };
  const said = note?.revision === revision ? note.text : "";
  const panel = stopped && (
    <StoppedPrompt
      resend={stopped.resend}
      failed={stopped.failed}
      onSend={() => sendAgain(stopped.resend)}
      onClose={() => setStopped(null)}
    />
  );
  if (!bannerShows(limits, dismissed.get(session) ?? 0)) {
    if (!said && !panel) return null;
    return (
      <>
        {said && (
          <p role="status" className="px-3 py-1 text-xs text-secondary">
            {said}
          </p>
        )}
        {panel}
      </>
    );
  }
  return (
    <>
      <LimitBanner
        limits={limits}
        recovery={
          !limits.agent_cli &&
          !limits.slash_commands && <LimitRecovery id={session} seq={limits.seq} running={running || limits.running} />
        }
        now={Date.now()}
        running={running || limits.running}
        busy={busy}
        note={said}
        onSwitchAccount={(account) =>
          void act(
            () => sessionSwitchAccount(session, account),
            `Moved to ${accountLabel(account)}: the next prompt runs there.`,
          )
        }
        onSwitchModel={(model) =>
          void act(
            async () => {
              const result = await sessionFailover(session, limits.seq, model);
              if (result.done.type !== "switched_model") throw new Error(outcomeText(result));
            },
            "Switched to model " + model + ".",
          )
        }
        onSwitchAgent={(name, command) =>
          void act(
            () => switchAgent(session, command),
            `Moved to ${name}: the next prompt carries the conversation so far.`,
          )
        }
        onDismiss={() => {
          if (client.getQueryData<{ due: number }>(["limit-recovery", session, limits.seq])?.due) return;
          dismissed.set(session, limits.seq);
          setHidden(limits.seq);
        }}
      />
      {panel}
    </>
  );
}

export interface StoppedPromptProps {
  resend: Resend;
  /** Why it could not go once more; empty while the window waits for the user. */
  failed: string;
  onSend: () => void;
  onClose: () => void;
}

type Copy = "idle" | "done" | "failed";
const COPY: Record<Copy, string> = { idle: "Copy prompt", done: "Copied", failed: "Could not copy" };

/** The prompt a limit stopped: whether it goes once more, with what its turn already did, or why it could not go. A
 * copy goes to the clipboard, never into the composer, whose draft stays as the user left it. */
export function StoppedPrompt({ resend, failed, onSend, onClose }: StoppedPromptProps) {
  const t = useTranslation();
  const [copied, setCopied] = useState<Copy>("idle");
  const copy = () => {
    void navigator.clipboard.writeText(resend.text).then(
      () => setCopied("done"),
      () => setCopied("failed"),
    );
  };
  const lines = failed ? [failed] : confirmLines(resend);
  return (
    <AlertRoot tone={failed ? "danger" : "warning"} open aria-label="Stopped prompt">
      <AlertIcon />
      <AlertContent>
        <AlertTitle>{failed ? "The stopped prompt was not sent again" : "Send the stopped prompt again?"}</AlertTitle>
        <AlertDescription>
          <p className="truncate">{`“${promptLine(resend)}”`}</p>
          {lines.map((line) => (
            <p key={line} className="mt-1">
              {line}
            </p>
          ))}
          {!failed && resend.actions.length > 0 && (
            <ul aria-label="What its turn did" className="mt-1 list-disc ps-4">
              {listedActions(resend.actions).map((action) => (
                <li key={action} className="truncate">
                  {action}
                </li>
              ))}
            </ul>
          )}
        </AlertDescription>
        <div className="mt-2 flex flex-wrap gap-2">
          {!failed && (
            <Button size="sm" variant="primary" onClick={onSend}>
              Send it again
            </Button>
          )}
          <Button size="sm" variant="secondary" onClick={copy}>
            {COPY[copied]}
          </Button>
          <Button size="sm" variant="ghost" onClick={onClose}>
            {failed ? t("Close") : "Don't send"}
          </Button>
        </div>
      </AlertContent>
    </AlertRoot>
  );
}

export interface LimitBannerProps {
  recovery?: React.ReactNode;
  limits: SessionLimits;
  /** Milliseconds since the Unix epoch. */
  now: number;
  running: boolean;
  busy: boolean;
  /** What the last switch did, or why it was refused. */
  note: string;
  onSwitchAccount: (account: string) => void;
  onSwitchAgent: (name: string, command: string[]) => void;
  onSwitchModel?: (model: string) => void;
  onDismiss: () => void;
}

/** The banner itself, from what `session_limits` says; the page and the tests render it alike. */
export function LimitBanner({
  recovery,
  limits,
  now,
  running,
  busy,
  note,
  onSwitchAccount,
  onSwitchAgent,
  onSwitchModel,
  onDismiss,
}: LimitBannerProps) {
  const t = useTranslation();
  const reset = formatReset(limits.resets_at, now);
  const who = limits.accounts_supported ? `${limits.agent} · ${accountLabel(limits.account)}` : limits.agent;
  const suggestion = limits.suggestion;
  const suggested = suggestion.type === "switch_account" ? suggestion.account : null;
  // Any other account no limit holds is one press away too; the suggested one comes first.
  const others = limits.accounts.filter(
    (account) => !account.current && !account.limited && account.name !== suggested,
  );
  const waiting = suggestion.type === "wait" || suggestion.type === "stop" ? suggestionText(suggestion, now) : "";
  const lines = [
    limits.agent_cli ? "Agent moves to another of its accounts itself; /account in the session picks one." : "",
    waiting,
    running ? "A switch waits for the turn to end." : "",
    note,
  ].filter(Boolean);
  return (
    <div role="alert" aria-label="Usage limit reached" className="flex flex-none flex-col pb-1">
      <ActivityPill
        icon="circle-alert"
        iconClass="text-danger"
        label={limits.chatgpt ? t("ChatGPT usage limit reached") : "Usage limit reached"}
        detail={reset ? `${who} · ${reset}` : who}
        defaultOpen
      >
        <div className="px-1">
          <p className="text-secondary">{lines.join(" ")}</p>
          {limits.limits && limits.limits.windows.length > 0 && (
            <div className="mt-2">
              <LimitBars limits={limits.limits} now={now} />
            </div>
          )}
          {recovery}
          {(limits.chatgpt ||
            suggestion.type === "switch_account" ||
            suggestion.type === "switch_agent" ||
            suggestion.type === "switch_model" ||
            others.length > 0) && (
            <div className="mt-2 flex flex-wrap gap-2">
              {limits.chatgpt && <ChatGptUsageButton variant="secondary" />}
              {suggestion.type === "switch_account" && (
                <Button
                  size="sm"
                  variant="primary"
                  disabled={busy || running}
                  onClick={() => onSwitchAccount(suggestion.account)}
                >
                  {suggestionText(suggestion, now)}
                </Button>
              )}
              {suggestion.type === "switch_model" && onSwitchModel && (
                <Button
                  size="sm"
                  variant="primary"
                  disabled={busy || running}
                  onClick={() => onSwitchModel(suggestion.model)}
                >
                  {suggestionText(suggestion, now)}
                </Button>
              )}
              {suggestion.type === "switch_agent" && (
                <Button
                  size="sm"
                  variant="primary"
                  disabled={busy || running}
                  onClick={() => onSwitchAgent(suggestion.name, suggestion.command)}
                >
                  {suggestionText(suggestion, now)}
                </Button>
              )}
              {others.map((account) => (
                <Button
                  key={account.name}
                  size="sm"
                  variant="secondary"
                  disabled={busy || running}
                  onClick={() => onSwitchAccount(account.name)}
                >
                  {`Switch to ${accountLabel(account.name)}`}
                </Button>
              ))}
            </div>
          )}
          <Button size="sm" variant="ghost" className="mt-2" onClick={onDismiss}>
            {t("Dismiss")}
          </Button>
        </div>
      </ActivityPill>
    </div>
  );
}
