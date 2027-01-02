// The parts of "Use in another app (MCP)", each drawn from what it is given: the wizard's three steps, the row that
// copies a value, a code with its time left, a sign-in that waits for the owner, the tools an app gets and the webhook
// receivers. `external-mcp-settings.tsx` holds their state and calls the app. The layout follows T3 Code's wizard and
// consent page, apps/web/src/components/mcp/UseInAnotherAppDialog.tsx and
// apps/web/src/components/auth/ConnectAgentSurface.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { cn } from "cn";
import type { ReactNode } from "react";
import type { ClientAccessView, PairingTicket } from "./client-access-ipc";
import type { ExternalMcpView, LevelView, PendingView } from "./external-mcp-ipc";
import {
  MCP_APPS,
  OTHER_MCP_APP_STEPS,
  accessGoesTo,
  askedFor,
  clock,
  handoffAction,
  pendingLine,
  reachProblem,
  subscriptionLine,
  subscriptionOwner,
  toolCount,
  toolNote,
  type McpApp,
  type Reach,
  type ToolGroup,
} from "./external-mcp-model";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { SettingsRow } from "./settings-layout";

/** What the wizard is set up for: one of the apps with a known way in, or any other. */
export type Choice = McpApp | "other";

const CARD =
  "rounded-control border border-border text-left outline-none hover:bg-surface-muted focus-visible:outline-2 focus-visible:outline-accent";
const PICKED = "aria-pressed:border-accent aria-pressed:bg-accent/8";
const CHECKED = "aria-checked:border-accent aria-checked:bg-accent/8";

/** Why the wizard cannot run, and what to do about it. */
export function GateMessage({
  title,
  lines = [],
  children,
}: {
  title: string;
  lines?: string[];
  children?: ReactNode;
}) {
  return (
    <section className="grid gap-3">
      <h3 className="text-base font-semibold">{title}</h3>
      {lines.filter(Boolean).map((line) => (
        <p key={line} className="text-sm break-words text-muted">
          {line}
        </p>
      ))}
      {children}
    </section>
  );
}

/** The steps of the wizard. A step past the current one opens only with Next. */
export function WizardSteps({ current, onStep }: { current: number; onStep: (step: number) => void }) {
  const t = useTranslation();
  return (
    <ol
      aria-label={t("Setup progress")}
      className="grid grid-cols-3 gap-1 rounded-panel bg-surface-muted p-1 ring-1 ring-foreground/5"
    >
      {[t("App"), t("Access"), t("Connect")].map((label, index) => (
        <li key={label} className="min-w-0">
          <button
            type="button"
            aria-current={index === current ? "step" : undefined}
            disabled={index > current}
            onClick={() => onStep(index)}
            className="flex w-full min-w-0 items-center gap-2 rounded-control px-2.5 py-2 text-left text-secondary outline-none hover:bg-surface focus-visible:ring-2 focus-visible:ring-accent focus-visible:ring-inset disabled:hover:bg-transparent aria-[current=step]:bg-surface aria-[current=step]:text-foreground aria-[current=step]:shadow-resting aria-[current=step]:ring-1 aria-[current=step]:ring-foreground/5 aria-[current=step]:ring-inset"
          >
            <span
              aria-hidden
              className={cn(
                "grid size-5 shrink-0 place-items-center rounded-full text-sm font-medium ring-1",
                index < current && "bg-accent text-accent-foreground ring-accent",
                index === current && "bg-accent/10 text-accent ring-accent/30",
                index > current && "bg-surface text-secondary ring-foreground/10",
              )}
            >
              {index < current ? <Icon name="check" className="size-3.5" /> : index + 1}
            </span>
            <span className="min-w-0 truncate text-sm font-medium">{label}</span>
          </button>
        </li>
      ))}
    </ol>
  );
}

/** An app's mark, or its first letter where Agent has none. */
function AppMark({ app, marks }: { app: McpApp; marks: Record<string, string> }) {
  const mark = app.brand ? marks[app.brand] : undefined;
  return (
    <span
      aria-hidden
      className="grid size-10 place-items-center rounded-control bg-surface-muted text-sm font-medium ring-1 ring-foreground/10"
    >
      {mark ? <img src={mark} alt="" className="size-6" /> : app.name.slice(0, 1)}
    </span>
  );
}

/** Step 1: which app is being connected. */
export function AppStep({
  choice,
  marks,
  onChoose,
}: {
  choice: Choice | null;
  /** Brand marks by name, from `brands.ts`. */
  marks: Record<string, string>;
  onChoose: (choice: Choice) => void;
}) {
  const t = useTranslation();
  return (
    <section className="grid gap-3">
      <h3 className="text-sm font-medium">{t("Which app?")}</h3>
      <div className="grid grid-cols-3 gap-2 sm:grid-cols-4">
        {MCP_APPS.map((app) => (
          <button
            key={app.id}
            type="button"
            aria-pressed={choice === app}
            onClick={() => onChoose(app)}
            className={cn("flex min-w-0 flex-col items-center gap-2 px-1 py-3", CARD, "border-transparent", PICKED)}
          >
            <AppMark app={app} marks={marks} />
            <span className="max-w-full truncate text-xs font-medium">{app.name}</span>
          </button>
        ))}
      </div>
      <button
        type="button"
        aria-pressed={choice === "other"}
        onClick={() => onChoose("other")}
        className={cn("w-full px-3 py-2.5 text-sm font-medium", CARD, PICKED, "text-center")}
      >
        {t("Something else…")}
      </button>
    </section>
  );
}

function LevelOptions({
  levels,
  level,
  label,
  labelledBy,
  disabled = false,
  detail,
  onLevel,
}: {
  levels: LevelView[];
  level: LevelView | null;
  label?: string;
  labelledBy?: string;
  disabled?: boolean;
  detail?: (level: LevelView) => string;
  onLevel: (level: LevelView) => void;
}) {
  const t = useTranslation();
  return (
    <div role="radiogroup" aria-label={label} aria-labelledby={labelledBy} className="grid gap-2">
      {levels.map((option) => (
        <button
          key={option.level}
          type="button"
          role="radio"
          aria-checked={option.level === level?.level}
          disabled={disabled}
          onClick={() => onLevel(option)}
          className={cn("grid gap-0.5 px-3 py-2.5", CARD, CHECKED)}
        >
          <span className="text-sm font-medium">{t(option.title)}</span>
          <span className="text-xs text-muted">
            {t(option.description)}
            {detail && ` ${detail(option)}`}
          </span>
        </button>
      ))}
    </div>
  );
}

/** Step 2: what the app may do: the levels this computer offers, the least first. */
export function AccessStep({
  heading,
  levels,
  level,
  mcp,
  onLevel,
}: {
  heading: string;
  levels: LevelView[];
  level: LevelView | null;
  mcp: ExternalMcpView;
  onLevel: (level: LevelView) => void;
}) {
  const t = useTranslation();
  return (
    <section className="grid gap-3">
      <h3 className="text-sm font-medium">{heading}</h3>
      <LevelOptions
        label={heading}
        levels={levels}
        level={level}
        detail={(option) => t("Tools: {count}.", { count: toolCount(mcp, option) })}
        onLevel={onLevel}
      />
      <p className="text-xs text-muted">
        {t(
          "Threads the app starts stay within this level, and no level lets an app approve an action. To change the level later, revoke the app and connect it again.",
        )}
      </p>
    </section>
  );
}

function CopyButton({ label, copied, onCopy }: { label: string; copied: boolean; onCopy: () => void }) {
  const t = useTranslation();
  return (
    <Button
      size="sm"
      variant="ghost"
      className="size-6 shrink-0 p-0"
      aria-label={copied ? t("Copied") : t("Copy {line}", { line: label })}
      onClick={onCopy}
    >
      <Icon name={copied ? "check" : "copy"} className="size-3.5" />
    </Button>
  );
}

/** A value to copy, with the button that copies it. */
function CopyRow({
  label,
  value,
  copied,
  onCopy,
}: {
  label: string;
  value: string;
  copied: boolean;
  onCopy: () => void;
}) {
  return (
    <div className="flex min-w-0 items-center gap-2 rounded-control border border-border bg-surface-muted/50 px-3 py-2">
      <span className="shrink-0 text-xs text-muted">{label}</span>
      <code className="min-w-0 flex-1 text-sm break-all select-all">{value}</code>
      <CopyButton label={label} copied={copied} onCopy={onCopy} />
    </div>
  );
}

/** The one-time code that approves a sign-in at `level`. It is made on the click, and never copied by itself. */
export function ApprovalCode({
  level,
  ticket,
  used = false,
  now,
  pending,
  error,
  copied,
  onMint,
  onCopy,
}: {
  level: LevelView;
  /** The code made last, or null before the first. */
  ticket: PairingTicket | null;
  /** Client access no longer holds the code before its time ran out: it was redeemed, or cancelled. */
  used?: boolean;
  now: number;
  pending: boolean;
  error: string;
  copied: boolean;
  onMint: () => void;
  onCopy: () => void;
}) {
  const t = useTranslation();
  const expired = ticket !== null && now >= ticket.expires;
  const live = ticket !== null && !expired && !used;
  return (
    <div className="grid gap-1.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-sm">{t("Code to approve {level}", { level: t(level.title) })}</span>
        {!live && (
          <Button size="sm" variant="secondary" disabled={pending} onClick={onMint}>
            {pending ? t("Getting code…") : ticket === null ? t("Get code") : t("New code")}
          </Button>
        )}
      </div>
      {ticket !== null &&
        (live ? (
          <>
            <CopyRow label={t("Code")} value={ticket.code} copied={copied} onCopy={onCopy} />
            <p role="status" className="text-xs text-muted">
              {t("Expires {time} · one use", { time: clock(ticket.expires, now) })}
            </p>
          </>
        ) : (
          <p role="status" className="text-xs text-muted">
            {expired
              ? t("The code expired.")
              : t("This code no longer works: an app signed in with it, or it was cancelled.")}
          </p>
        ))}
      {error && (
        <p role="alert" className="text-xs break-words text-danger">
          {error}
        </p>
      )}
    </div>
  );
}

function TextButton({ onClick, children }: { onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="justify-self-start rounded-sm text-sm font-medium underline-offset-4 outline-none hover:underline focus-visible:outline-2 focus-visible:outline-accent"
    >
      {children}
    </button>
  );
}

/** Step 3: hand the app the address, and approve its sign-in. */
export function ConnectStep({
  choice,
  idleDays,
  reaches,
  reach,
  anotherWay,
  copied,
  code,
  onReach,
  onAnotherWay,
  onCopy,
  onOpen,
  onHandOff,
}: {
  choice: Choice;
  /** An OAuth grant expires this many days after sign-in, even while in use. */
  idleDays: number;
  /** Every address the endpoint answers under. */
  reaches: Reach[];
  /** The one the app is given. */
  reach: Reach | null;
  /** The steps by hand are shown in place of the one click or the commands. */
  anotherWay: boolean;
  /** What was copied last: "url", "message", or a command's text. */
  copied: string;
  /** The code part, drawn by the container that makes the code. */
  code: ReactNode;
  onReach: (reach: Reach) => void;
  onAnotherWay: (shown: boolean) => void;
  onCopy: (what: string, text: string) => void;
  onOpen: (link: string) => void;
  /** The primary button: copies what the app needs, then opens the app's page. */
  onHandOff: (app: McpApp) => void;
}) {
  const t = useTranslation();
  const app = choice === "other" ? null : choice;
  const problem = reachProblem(app, reach, t);
  const action = app && reach && !problem ? handoffAction(app, reach.url, t) : null;
  const commands = app && reach && !problem && app.handoff.kind === "commands" ? app.handoff.commands(reach.url) : [];
  const byHand = anotherWay || app === null;
  const message = app && reach && app.handoff.kind === "copy-message" ? app.handoff.message(reach.url) : "";
  const note = app?.note && <p className="text-xs text-muted">{t(app.note)}</p>;
  return (
    <section className="grid gap-4">
      {reaches.length > 1 && (
        <fieldset className="grid gap-2">
          <legend className="text-sm font-medium">{t("Reach this computer via")}</legend>
          <div role="radiogroup" aria-label={t("Reach this computer via")} className="grid gap-1">
            {reaches.map((option) => (
              <button
                key={option.origin}
                type="button"
                role="radio"
                aria-checked={option.origin === reach?.origin}
                disabled={!option.usable}
                onClick={() => onReach(option)}
                className={cn("grid gap-0.5 px-3 py-1.5 disabled:opacity-60", CARD, CHECKED)}
              >
                <span className="text-sm break-all">{option.label}</span>
                <span className="text-xs text-muted">{t(option.note)}</span>
              </button>
            ))}
          </div>
        </fieldset>
      )}
      {problem && (
        <AlertRoot tone="warning">
          <AlertIcon />
          <AlertContent>
            <AlertTitle>
              {app ? t("{name} cannot reach this address", { name: app.name }) : t("No address to give the app")}
            </AlertTitle>
            <AlertDescription>{problem}</AlertDescription>
          </AlertContent>
        </AlertRoot>
      )}
      {!byHand && app && action && (
        <div className="grid gap-2">
          <Button variant="primary" className="w-full" onClick={() => onHandOff(app)}>
            {action.label}
          </Button>
          {note}
        </div>
      )}
      {!byHand && app && commands.length > 0 && (
        <div className="grid gap-2">
          <ol aria-label={t("Commands for {name}", { name: app.name })} className="grid gap-2">
            {commands.map((command) => (
              <li
                key={command}
                className="flex min-w-0 items-center gap-2 rounded-control border border-border bg-surface-muted/50 px-3 py-2"
              >
                <code className="min-w-0 flex-1 text-xs break-all select-all">{command}</code>
                <CopyButton label={command} copied={copied === command} onCopy={() => onCopy(command, command)} />
              </li>
            ))}
          </ol>
          <p className="text-xs text-muted">{t("Run these where {name} runs.", { name: app.name })}</p>
          {note}
        </div>
      )}
      {reach && (
        <CopyRow label="URL" value={reach.url} copied={copied === "url"} onCopy={() => onCopy("url", reach.url)} />
      )}
      {byHand && message && (
        <CopyRow
          label={t("Message")}
          value={message}
          copied={copied === "message"}
          onCopy={() => onCopy("message", message)}
        />
      )}
      {byHand && (
        <ol className="list-decimal space-y-1 ps-5 text-sm">
          {(app?.steps ?? OTHER_MCP_APP_STEPS).map((step) => (
            <li key={step}>{t(step)}</li>
          ))}
        </ol>
      )}
      {byHand && app === null && (
        <p className="text-xs text-muted">{t("Apps that require their own client ID cannot connect.")}</p>
      )}
      {byHand && app?.docs && (
        <TextButton onClick={() => onOpen(app.docs ?? "")}>{t("{name} help", { name: app.name })}</TextButton>
      )}
      {code}
      {app !== null && (
        <TextButton onClick={() => onAnotherWay(!anotherWay)}>
          {!anotherWay
            ? t("Set up another way")
            : app.handoff.kind === "commands"
              ? t("Back to commands")
              : t("Back to one click")}
        </TextButton>
      )}
      <p className="text-xs text-muted">
        {t(
          "Type the code on the sign-in page the app opens, or approve the sign-in in Agent. Access expires {days} days after sign-in; you can revoke it sooner.",
          { days: idleDays },
        )}
      </p>
    </section>
  );
}

/** A sign-in that waits: who asks, where the access goes, what the owner lets it do, and the two answers. */
export function ApprovalCard({
  pending,
  levels,
  level,
  now,
  armed,
  busy,
  error,
  onLevel,
  onApprove,
  onDeny,
}: {
  pending: PendingView;
  levels: LevelView[];
  /** The owner's choice. Null until they make one: what the app asked for is shown, never taken. */
  level: LevelView | null;
  now: number;
  /** Approve works only once the card has been on screen for a moment. */
  armed: boolean;
  busy: "approve" | "deny" | null;
  error: string;
  onLevel: (level: LevelView) => void;
  onApprove: () => void;
  onDeny: () => void;
}) {
  const t = useTranslation();
  const goes = accessGoesTo(pending);
  const asked = askedFor(pending);
  return (
    <form
      aria-label={t("Sign-in of {app}", { app: pending.app })}
      className="grid gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        if (armed && level && busy === null) onApprove();
      }}
    >
      <div className="grid gap-1">
        <h3 className="text-base font-medium break-words">{t("Connect {app}", { app: pending.app })}</h3>
        <p className="text-sm text-muted">
          {t("This app wants to use the threads in every project on this computer.")}
        </p>
      </div>
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1 text-sm">
        <dt className="text-muted">{t("App")}</dt>
        <dd className="min-w-0 break-words">
          {pending.app} <span className="text-muted">{t("· name set by the app")}</span>
        </dd>
        <dt className="text-muted">{t("Access goes to")}</dt>
        <dd className="min-w-0 break-words">
          <span className="font-medium">{goes.host}</span> <span className="text-muted">{t(goes.note)}</span>
        </dd>
        {asked && (
          <>
            <dt className="text-muted">{t("It asked for")}</dt>
            <dd className="min-w-0 break-words">
              {t(asked)} <span className="text-muted">{t("· you decide below")}</span>
            </dd>
          </>
        )}
      </dl>
      <p className="text-xs text-muted">
        {t("Only approve a sign-in you just started.")} {pendingLine(pending, now, t)}.
      </p>
      <div className="grid gap-2">
        <span id={`approve-${pending.id}-access`} className="text-sm font-medium">
          {t("What it may do")}
        </span>
        <LevelOptions
          labelledBy={`approve-${pending.id}-access`}
          levels={levels}
          level={level}
          disabled={busy !== null}
          onLevel={onLevel}
        />
      </div>
      {error && (
        <p role="alert" className="text-sm break-words text-danger">
          {error}
        </p>
      )}
      <div className="flex flex-wrap justify-end gap-2">
        <Button type="button" variant="secondary" disabled={busy !== null} onClick={onDeny}>
          {busy === "deny" ? t("Denying…") : t("Deny")}
        </Button>
        <Button type="submit" variant="primary" disabled={!armed || level === null || busy !== null}>
          {busy === "approve"
            ? t("Approving…")
            : level === null
              ? t("Choose what it may do")
              : t("Approve {level}", { level: t(level.title) })}
        </Button>
      </div>
    </form>
  );
}

/** The sign-ins that wait, each with the button that opens it for the owner's answer. */
export function PendingList({
  pending,
  now,
  onReview,
}: {
  pending: PendingView[];
  now: number;
  onReview: (request: string) => void;
}) {
  const t = useTranslation();
  return (
    <ul aria-label={t("Sign-ins waiting for your approval")} className="divide-y divide-border/50">
      {pending.map((waiting) => {
        const goes = accessGoesTo(waiting);
        return (
          <li key={waiting.id} className="flex flex-wrap items-center gap-2 px-3 py-2.5 sm:px-4">
            <div className="grid min-w-0 flex-1 gap-0.5">
              <span className="truncate text-sm font-medium">{waiting.app}</span>
              <span className="text-xs break-words text-muted">
                {t("Access goes to")} {goes.host} {t(goes.note)} · {pendingLine(waiting, now, t)}
              </span>
            </div>
            <Button
              size="sm"
              variant="primary"
              aria-label={t("Review {name}", { name: waiting.app })}
              onClick={() => onReview(waiting.id)}
            >
              {t("Review|button")}
            </Button>
          </li>
        );
      })}
    </ul>
  );
}

/** The tools an app gets, by the permission that gives them. */
export function ToolList({ groups }: { groups: ToolGroup[] }) {
  const t = useTranslation();
  return (
    <div className="grid gap-3">
      {groups.map((group) => (
        <div key={group.scope} className="grid gap-1">
          <h4 className="text-xs font-medium">{t(group.title)}</h4>
          <ul aria-label={t(group.title)} className="grid gap-0.5">
            {group.tools.map((tool) => {
              const note = toolNote(tool);
              return (
                <li key={tool.name} className="flex flex-wrap items-baseline gap-x-2 text-xs">
                  <span className={tool.offered ? "" : "text-muted line-through"}>{t(tool.title)}</span>
                  <code className="text-muted">{tool.name}</code>
                  {note && <span className="text-muted">{t(note)}</span>}
                </li>
              );
            })}
          </ul>
        </div>
      ))}
    </div>
  );
}

/** Webhook delivery: the switch, the receivers the owner allows, and the subscriptions apps hold. */
export function WebhookRows({
  mcp,
  access,
  text,
  busy,
  locked,
  onToggle,
  onText,
  onAllow,
  onForget,
  onEnd,
}: {
  mcp: ExternalMcpView;
  access: ClientAccessView;
  /** The receiver being typed. */
  text: string;
  busy: boolean;
  /** The settings file cannot be used, so nothing can be changed. */
  locked: boolean;
  onToggle: (enabled: boolean) => void;
  onText: (text: string) => void;
  onAllow: () => void;
  onForget: (origin: string) => void;
  onEnd: (id: string) => void;
}) {
  const t = useTranslation();
  const { webhooks } = mcp;
  return (
    <>
      <SettingsRow
        id="event-webhooks"
        title={t("Send events to webhooks")}
        description={t(
          "A paired app can ask Agent to call an address when a thread finishes or needs input. Only the receivers listed here are called.",
        )}
        control={
          <Switch
            aria-label={t("Send events to webhooks")}
            checked={webhooks.enabled}
            disabled={busy || locked}
            onCheckedChange={(enabled) => onToggle(enabled)}
          />
        }
      />
      <SettingsRow
        id="webhook-receivers"
        title={t("Webhook receivers")}
        description={t("Enter an HTTPS origin or local HTTP origin. Omit the path, query and fragment.")}
      >
        <form
          className="flex items-center gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            onAllow();
          }}
        >
          <div className="min-w-0 flex-1">
            <Input
              label={t("Receiver")}
              hideLabel
              placeholder="https://hooks.example.com"
              value={text}
              disabled={busy || locked}
              onChange={(event) => onText(event.target.value)}
            />
          </div>
          <Button type="submit" size="sm" variant="secondary" disabled={busy || locked || !text.trim()}>
            {t("Allow receiver")}
          </Button>
        </form>
        {webhooks.origins.length > 0 && (
          <ul aria-label={t("Webhook receivers")} className="mt-2 grid gap-1">
            {webhooks.origins.map((origin) => (
              <li key={origin} className="flex items-center gap-2">
                <code className="min-w-0 flex-1 text-xs break-all select-all">{origin}</code>
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={busy || locked}
                  aria-label={t("Remove {name}", { name: origin })}
                  onClick={() => onForget(origin)}
                >
                  {t("Remove")}
                </Button>
              </li>
            ))}
          </ul>
        )}
      </SettingsRow>
      {webhooks.subscriptions.map((subscription) => (
        <SettingsRow
          key={subscription.id}
          title={`${subscriptionOwner(subscription, access, t)} · ${subscription.event}`}
          description={<span className="break-all">{subscription.url}</span>}
          status={
            <span className={subscription.last_error ? "text-warning" : undefined}>
              {subscriptionLine(subscription, mcp.now, t)}
            </span>
          }
          control={
            <Button
              size="sm"
              variant="secondary"
              disabled={busy}
              aria-label={t("End the subscription to {url}", { url: subscription.url })}
              onClick={() => onEnd(subscription.id)}
            >
              {t("End")}
            </Button>
          }
        />
      ))}
    </>
  );
}
