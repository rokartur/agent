// The banner over a session's composer once its account's usage limit is reached: when it resets, and what the failover
// offers. In `auto` mode the window makes that switch itself, once a limit, after the turn ends. It sends the stopped
// prompt once more by itself only when its turn did nothing that could happen twice and no new draft waits; otherwise
// it asks here first. That send goes past the composer, so the draft there stays as it is, and a send that fails says
// why and is never retried. The banner reads only this session's records and the limits the window saw.
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { openUsage } from "./chatgpt-plan";
import { BannerButton, ComposerBanner } from "./composer-banner";
import { Icon } from "./icon";
import { useLocale, useTranslation } from "./internationalization";
import { sendPrompt, switchAgent } from "./ipc";
import { limitLine } from "./limit-line";
import { LimitRecovery, useLimitStatus } from "./limit-recovery";
import {
  accountLabel,
  bannerShows,
  confirmLines,
  failureText,
  listedActions,
  movedText,
  outcomeText,
  promptLine,
  resendFailed,
  suggestionText,
  type Resend,
  type SessionLimits,
} from "./providers";
import { sessionFailover, sessionLimits, sessionSwitchAccount } from "./providers-ipc";
import { upcoming } from "./thread-usage-model";
import { ProviderMark } from "./usage-mark";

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
  const t = useTranslation();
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
  const shows = bannerShows(limits, dismissed.get(session) ?? 0);
  const turns = running || !!limits?.running;
  const recovers = shows && !limits.agent_cli && !limits.slash_commands && !turns;
  const recovery = useLimitStatus(session, limits?.seq, recovers);
  const said = note?.revision === revision ? note.text : "";
  return (
    <>
      {shows ? (
        <LimitBanner
          limits={limits}
          due={(recovers && recovery?.due) || 0}
          recovery={recovers && recovery && <LimitRecovery id={session} seq={limits.seq} status={recovery} />}
          now={Date.now()}
          running={turns}
          busy={busy}
          note={said || (recovers && !recovery?.due && recovery?.reason) || ""}
          onSwitchAccount={(account) => void act(() => sessionSwitchAccount(session, account), movedText(account))}
          onSwitchModel={(model) =>
            void act(
              async () => {
                const result = await sessionFailover(session, limits.seq, model);
                if (result.done.type !== "switched_model") throw new Error(outcomeText(result));
              },
              t("Switched to model {model}.", { model }),
            )
          }
          onSwitchAgent={(name, command) =>
            void act(
              () => switchAgent(session, command),
              t("Moved to {name}: the next prompt carries the conversation so far.", { name }),
            )
          }
          // A planned retry must stay in sight.
          onDismiss={
            recovery?.due
              ? undefined
              : () => {
                  dismissed.set(session, limits.seq);
                  setHidden(limits.seq);
                }
          }
        />
      ) : (
        said && <ComposerBanner icon={<Icon name="gauge" className="size-3" />} title={said} />
      )}
      {stopped && (
        <StoppedPrompt
          resend={stopped.resend}
          failed={stopped.failed}
          onSend={() => sendAgain(stopped.resend)}
          onClose={() => setStopped(null)}
        />
      )}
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
    <ComposerBanner
      variant={failed ? "error" : "warning"}
      aria-label={t("Stopped prompt")}
      icon={<Icon name={failed ? "circle-alert" : "triangle-alert"} className="size-3" />}
      title={failed ? t("The stopped prompt was not sent again") : t("Send the stopped prompt again?")}
      description={promptLine(resend)}
      actions={
        <>
          {!failed && <BannerButton onClick={onSend}>{t("Send it again")}</BannerButton>}
          <BannerButton onClick={copy}>{t(COPY[copied])}</BannerButton>
          <BannerButton onClick={onClose}>{failed ? t("Close") : t("Don't send")}</BannerButton>
        </>
      }
    >
      {(lines.length > 0 || resend.actions.length > 0) && (
        <div className="composer-banner-body text-muted wrap-anywhere">
          {lines.map((line) => (
            <p key={line}>{line}</p>
          ))}
          {!failed && resend.actions.length > 0 && (
            <ul aria-label={t("What its turn did")} className="list-disc ps-4">
              {listedActions(resend.actions).map((action) => (
                <li key={action} className="truncate">
                  {action}
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </ComposerBanner>
  );
}

export interface LimitBannerProps {
  recovery?: React.ReactNode;
  /** When the stopped prompt goes again by itself, in milliseconds; 0 when it does not. */
  due?: number;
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
  onDismiss?: () => void;
}

/** The banner itself, from what `session_limits` says. The bars of each window are in the thread's details. */
export function LimitBanner({
  recovery,
  due = 0,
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
  const { translate: t, time, formattingLocale } = useLocale();
  const suggestion = limits.suggestion;
  const suggested = suggestion.type === "switch_account" ? suggestion.account : null;
  // Any other account no limit holds can be picked too; the suggested one comes first.
  const others = limits.accounts.filter(
    (account) => !account.current && !account.limited && account.name !== suggested,
  );
  const switches: { label: string; run: () => void }[] = [];
  if (suggestion.type === "switch_account")
    switches.push({ label: suggestionText(suggestion, now), run: () => onSwitchAccount(suggestion.account) });
  if (suggestion.type === "switch_model" && onSwitchModel)
    switches.push({ label: suggestionText(suggestion, now), run: () => onSwitchModel(suggestion.model) });
  if (suggestion.type === "switch_agent")
    switches.push({
      label: suggestionText(suggestion, now),
      run: () => onSwitchAgent(suggestion.name, suggestion.command),
    });
  for (const account of others)
    switches.push({
      label: t("Switch to {name}", { name: accountLabel(account.name) }),
      run: () => onSwitchAccount(account.name),
    });
  const line = limitLine(due, limits.resets_at * 1000, now);
  const description = [
    t(line.text, { time: upcoming(line.at, now, time, formattingLocale) }),
    limits.accounts.length > 1 && accountLabel(limits.account),
    limits.agent_cli && t("Agent moves to another of its accounts itself; /account in the thread picks one."),
    (suggestion.type === "wait" || suggestion.type === "stop") && suggestionText(suggestion, now),
    running && switches.length > 0 && t("A switch waits for the turn to end."),
    note,
  ].filter(Boolean);
  return (
    <ComposerBanner
      variant="warning"
      icon={
        limits.chatgpt ? <ProviderMark provider="codex" className="size-3" /> : <Icon name="gauge" className="size-3" />
      }
      title={limits.chatgpt ? t("ChatGPT usage limit reached") : t("Usage limit reached")}
      description={description.join(" · ")}
      onDismiss={onDismiss}
      actions={
        <>
          {recovery}
          {switches.length > 0 && (
            <Menu>
              <MenuTrigger render={<BannerButton disabled={busy || running} />}>{t("Switch…")}</MenuTrigger>
              <MenuContent side="top" align="end">
                {switches.map(({ label, run }) => (
                  <MenuItem key={label} onSelect={run}>
                    {label}
                  </MenuItem>
                ))}
              </MenuContent>
            </Menu>
          )}
          {limits.chatgpt && (
            <BannerButton onClick={openUsage}>
              {t("Manage usage")}
              <Icon name="external-link" className="size-3.5" />
            </BannerButton>
          )}
        </>
      }
    />
  );
}
