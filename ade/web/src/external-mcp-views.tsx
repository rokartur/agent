// The parts of "Use Agent in another app (MCP)", each drawn from what it is given: the wizard's three steps, the
// row that copies a value, a code with its time left, a sign-in that waits for the owner, the tools an app gets and
// the webhook receivers. `external-mcp-settings.tsx` holds their state and calls the app;
// `external-mcp-views.test.tsx` reads them. The layout follows T3 Code's wizard and consent page,
// apps/web/src/components/mcp/UseInAnotherAppDialog.tsx and apps/web/src/components/auth/ConnectAgentSurface.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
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
import { useTranslation } from "./internationalization";

/** What the wizard is set up for: one of the apps with a known way in, or any other. */
export type Choice = McpApp | "other";

export const WIZARD_STEPS = ["App", "Access", "Connect"] as const;

const CARD =
  "rounded-lg border border-border text-left outline-none hover:bg-surface-muted focus-visible:outline-2 focus-visible:outline-accent";
const PICKED = "aria-pressed:border-accent aria-pressed:bg-surface-muted";
const CHECKED = "aria-checked:border-accent aria-checked:bg-surface-muted";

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
      <h3 className="text-base font-medium">{title}</h3>
      {lines.filter(Boolean).map((line) => (
        <p key={line} className="text-sm break-words text-secondary">
          {line}
        </p>
      ))}
      {children}
    </section>
  );
}

/** The steps of the wizard. A step past the current one opens only with Next. */
export function WizardSteps({ current, onStep }: { current: number; onStep: (step: number) => void }) {
  return (
    <ol aria-label="Steps" className="flex items-center gap-1 text-sm">
      {WIZARD_STEPS.map((label, index) => (
        <li key={label} className="flex items-center gap-1">
          {index > 0 && (
            <span aria-hidden className="text-secondary">
              ›
            </span>
          )}
          <button
            type="button"
            aria-current={index === current ? "step" : undefined}
            disabled={index > current}
            onClick={() => onStep(index)}
            className="rounded-md px-2 py-1 text-secondary outline-none hover:bg-surface-muted focus-visible:outline-2 focus-visible:outline-accent disabled:opacity-50 disabled:hover:bg-transparent aria-[current=step]:font-medium aria-[current=step]:text-foreground"
          >
            {index + 1}. {label}
          </button>
        </li>
      ))}
    </ol>
  );
}

/** An app's mark, or its first letter where Agent has none. */
function AppMark({ app, marks }: { app: McpApp; marks: Record<string, string> }) {
  const mark = app.brand ? marks[app.brand] : undefined;
  return mark ? (
    <img src={mark} alt="" className="size-8" />
  ) : (
    <span
      aria-hidden
      className="flex size-8 items-center justify-center rounded-md bg-surface-muted text-sm font-medium"
    >
      {app.name.slice(0, 1)}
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
  return (
    <section className="grid gap-3">
      <h3 className="text-sm font-medium">Which app?</h3>
      <div className="grid grid-cols-3 gap-2 sm:grid-cols-4">
        {MCP_APPS.map((app) => (
          <button
            key={app.id}
            type="button"
            aria-pressed={choice === app}
            onClick={() => onChoose(app)}
            className={`flex min-w-0 flex-col items-center gap-2 px-1 py-3 ${CARD} ${PICKED}`}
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
        className={`w-full px-3 py-2.5 text-sm font-medium ${CARD} ${PICKED}`}
      >
        Something else…
      </button>
    </section>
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
  return (
    <section className="grid gap-3">
      <h3 className="text-sm font-medium">{heading}</h3>
      <div role="radiogroup" aria-label={heading} className="grid gap-2">
        {levels.map((option) => (
          <button
            key={option.level}
            type="button"
            role="radio"
            aria-checked={option.level === level?.level}
            onClick={() => onLevel(option)}
            className={`grid gap-0.5 px-3 py-2.5 ${CARD} ${CHECKED}`}
          >
            <span className="text-sm font-medium">{option.title}</span>
            <span className="text-xs text-secondary">{option.description}</span>
            <span className="text-xs text-secondary">
              {toolCount(mcp, option)} {toolCount(mcp, option) === 1 ? "tool" : "tools"}
            </span>
          </button>
        ))}
      </div>
      <p className="text-xs text-secondary">
        A thread the app starts keeps the level's permission mode as its limit, and the app acts only on threads within
        it. No level lets an app approve an action. The level is fixed when the app signs in: to change it, revoke the
        app and connect it again.
      </p>
    </section>
  );
}

/** A value to copy, with the button that copies it. */
export function CopyRow({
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
  const t = useTranslation();
  return (
    <div className="flex min-w-0 items-center gap-2 rounded-lg border border-border px-3 py-2">
      <span className="shrink-0 text-xs text-secondary">{label}</span>
      <code className="min-w-0 flex-1 text-sm break-all select-all">{value}</code>
      <Button size="sm" variant="ghost" aria-label={t("Copy {line}", { line: label })} onClick={onCopy}>
        {copied ? t("Copied") : t("Copy")}
      </Button>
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
        <span className="text-sm">
          Code to approve <span className="font-medium">{level.title}</span>
        </span>
        {!live && (
          <Button size="sm" variant="secondary" disabled={pending} onClick={onMint}>
            {pending ? "Getting code…" : ticket === null ? "Get code" : "New code"}
          </Button>
        )}
      </div>
      {ticket !== null &&
        (live ? (
          <>
            <CopyRow label={t("Code")} value={ticket.code} copied={copied} onCopy={onCopy} />
            <p role="status" className="text-xs text-secondary">
              Expires {clock(ticket.expires, now)} · one use · type it on the sign-in page the app opens
            </p>
          </>
        ) : (
          <p role="status" className="text-xs text-secondary">
            {expired
              ? "The code expired."
              : "This code no longer works: an app signed in with it, or it was cancelled."}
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

/** Step 3: hand the app the address, and approve its sign-in. */
export function ConnectStep({
  choice,
  level,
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
  level: LevelView;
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
  const problem = reachProblem(app, reach);
  const action = app && reach && !problem ? handoffAction(app, reach.url) : null;
  const commands = app && reach && !problem && app.handoff.kind === "commands" ? app.handoff.commands(reach.url) : [];
  const byHand = anotherWay || app === null;
  const message = app && reach && app.handoff.kind === "copy-message" ? app.handoff.message(reach.url) : "";
  return (
    <section className="grid gap-4">
      {reaches.length > 1 && (
        <fieldset className="grid gap-2">
          <legend className="text-sm font-medium">Reach this computer via</legend>
          <div role="radiogroup" aria-label="Reach this computer via" className="grid gap-1">
            {reaches.map((option) => (
              <button
                key={option.origin}
                type="button"
                role="radio"
                aria-checked={option.origin === reach?.origin}
                disabled={!option.usable}
                onClick={() => onReach(option)}
                className={`grid gap-0.5 px-3 py-1.5 disabled:opacity-60 ${CARD} ${CHECKED}`}
              >
                <span className="text-sm break-all">{option.label}</span>
                <span className="text-xs text-secondary">{option.note}</span>
              </button>
            ))}
          </div>
        </fieldset>
      )}
      {problem && (
        <AlertRoot tone="warning">
          <AlertIcon />
          <AlertContent>
            <AlertTitle>{app ? `${app.name} cannot reach this address` : "No address to give the app"}</AlertTitle>
            <AlertDescription>{problem}</AlertDescription>
          </AlertContent>
        </AlertRoot>
      )}
      {!byHand && app && action && (
        <div className="grid gap-2">
          <Button variant="primary" className="w-full" onClick={() => onHandOff(app)}>
            {action.label}
          </Button>
          {app.note && <p className="text-xs text-secondary">{app.note}</p>}
        </div>
      )}
      {!byHand && app && commands.length > 0 && (
        <div className="grid gap-2">
          <ol aria-label={`Commands for ${app.name}`} className="grid gap-1">
            {commands.map((command) => (
              <li key={command} className="flex min-w-0 items-center gap-2 rounded-lg border border-border px-3 py-2">
                <code className="min-w-0 flex-1 text-xs break-all select-all">{command}</code>
                <Button
                  size="sm"
                  variant="ghost"
                  aria-label={t("Copy {line}", { line: command })}
                  onClick={() => onCopy(command, command)}
                >
                  {copied === command ? t("Copied") : t("Copy")}
                </Button>
              </li>
            ))}
          </ol>
          <p className="text-xs text-secondary">Run these where {app.name} runs. Agent runs none of them.</p>
          {app.note && <p className="text-xs text-secondary">{app.note}</p>}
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
            <li key={step}>{step}</li>
          ))}
        </ol>
      )}
      {byHand && app === null && (
        <p className="text-xs text-secondary">Apps that require their own client ID cannot connect.</p>
      )}
      {byHand && app?.docs && (
        <div>
          <Button size="sm" variant="ghost" onClick={() => onOpen(app.docs ?? "")}>
            {app.name} help
          </Button>
        </div>
      )}
      {code}
      <p className="text-xs text-secondary">
        The app opens a sign-in page of this computer. Type the code there, or approve the sign-in in Agent, where it
        shows as waiting. Access through {level.title} expires {idleDays} {idleDays === 1 ? "day" : "days"} after
        sign-in. You can revoke it sooner.
      </p>
      {app !== null && (
        <div>
          <Button size="sm" variant="ghost" onClick={() => onAnotherWay(!anotherWay)}>
            {anotherWay
              ? app.handoff.kind === "commands"
                ? "Back to commands"
                : "Back to one click"
              : "Set up another way"}
          </Button>
        </div>
      )}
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
      aria-label={`Sign-in of ${pending.app}`}
      className="grid gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        if (armed && level && busy === null) onApprove();
      }}
    >
      <div className="grid gap-1">
        <h3 className="text-base font-medium break-words">Connect {pending.app}</h3>
        <p className="text-sm text-secondary">This app wants to use the threads in every project on this computer.</p>
      </div>
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1 text-sm">
        <dt className="text-secondary">{t("App")}</dt>
        <dd className="min-w-0 break-words">
          {pending.app} <span className="text-secondary">· name set by the app</span>
        </dd>
        <dt className="text-secondary">Access goes to</dt>
        <dd className="min-w-0 break-words">
          <span className="font-medium">{goes.host}</span> <span className="text-secondary">{goes.note}</span>
        </dd>
        {asked && (
          <>
            <dt className="text-secondary">It asked for</dt>
            <dd className="min-w-0 break-words">
              {asked} <span className="text-secondary">· you decide below</span>
            </dd>
          </>
        )}
      </dl>
      <p className="text-xs text-secondary">Only approve a sign-in you just started. {pendingLine(pending, now)}.</p>
      <div className="grid gap-2">
        <span id={`approve-${pending.id}-access`} className="text-sm font-medium">
          What it may do
        </span>
        <div role="radiogroup" aria-labelledby={`approve-${pending.id}-access`} className="grid gap-2">
          {levels.map((option) => (
            <button
              key={option.level}
              type="button"
              role="radio"
              aria-checked={option.level === level?.level}
              disabled={busy !== null}
              onClick={() => onLevel(option)}
              className={`grid gap-0.5 px-3 py-2.5 ${CARD} ${CHECKED}`}
            >
              <span className="text-sm font-medium">{option.title}</span>
              <span className="text-xs text-secondary">{option.description}</span>
            </button>
          ))}
        </div>
      </div>
      {error && (
        <p role="alert" className="text-sm break-words text-danger">
          {error}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" variant="primary" disabled={!armed || level === null || busy !== null}>
          {busy === "approve" ? "Approving…" : level === null ? "Choose what it may do" : `Approve ${level.title}`}
        </Button>
        <Button type="button" variant="secondary" disabled={busy !== null} onClick={onDeny}>
          {busy === "deny" ? "Denying…" : "Deny"}
        </Button>
      </div>
    </form>
  );
}

/** A sign-in in the list of those that wait. */
export function PendingRow({ pending, now, onReview }: { pending: PendingView; now: number; onReview: () => void }) {
  const t = useTranslation();
  const goes = accessGoesTo(pending);
  return (
    <li className="flex flex-wrap items-center gap-2 px-3 py-2">
      <div className="grid min-w-0 flex-1 gap-0.5">
        <span className="truncate text-sm font-medium">{pending.app}</span>
        <span className="text-sm break-words text-secondary">
          Access goes to {goes.host} {goes.note} · {pendingLine(pending, now)}
        </span>
      </div>
      <Badge tone="info">{t("Waiting")}</Badge>
      <Button size="sm" variant="primary" aria-label={`Review ${pending.app}`} onClick={onReview}>
        {t("Review")}
      </Button>
    </li>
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
  return (
    <ul
      aria-label="Sign-ins waiting for your approval"
      className="flex flex-col divide-y divide-border rounded-lg border border-border"
    >
      {pending.map((waiting) => (
        <PendingRow key={waiting.id} pending={waiting} now={now} onReview={() => onReview(waiting.id)} />
      ))}
    </ul>
  );
}

/** The tools an app gets, by the permission that gives them. */
export function ToolList({ groups }: { groups: ToolGroup[] }) {
  return (
    <div className="grid gap-3">
      {groups.map((group) => (
        <div key={group.scope} className="grid gap-1">
          <h4 className="text-sm font-medium">With {group.title}</h4>
          <ul aria-label={`Tools with ${group.title}`} className="grid gap-0.5">
            {group.tools.map((tool) => {
              const note = toolNote(tool);
              return (
                <li key={tool.name} className="flex flex-wrap items-baseline gap-x-2 text-sm">
                  <span className={tool.offered ? "" : "text-secondary line-through"}>{tool.title}</span>
                  <code className="text-xs text-secondary">{tool.name}</code>
                  {note && <span className="text-xs text-secondary">{note}</span>}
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
export function WebhooksPanel({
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
    <div className="grid gap-2">
      <Switch
        label="Send events to webhooks"
        checked={webhooks.enabled}
        disabled={busy || locked}
        onCheckedChange={(enabled) => onToggle(enabled)}
      />
      <p className="text-sm text-secondary">
        A paired app can ask Agent to call an address when a thread finishes or needs input. Off, Agent calls no address
        for an app: apps still poll or stream events over their own connection. On, it calls only the receivers listed
        here.
      </p>
      {webhooks.origins.length === 0 ? (
        <p className="text-sm text-secondary">No receiver is allowed.</p>
      ) : (
        <ul
          aria-label="Webhook receivers"
          className="flex flex-col divide-y divide-border rounded-lg border border-border"
        >
          {webhooks.origins.map((origin) => (
            <li key={origin} className="flex flex-wrap items-center gap-2 px-3 py-2">
              <code className="min-w-0 flex-1 text-sm break-all select-all">{origin}</code>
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
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          onAllow();
        }}
      >
        <Input
          label="Receiver"
          className="min-w-64 flex-1"
          placeholder="https://hooks.example.com"
          description="Enter an HTTPS origin or local HTTP origin. Omit the path, query and fragment."
          value={text}
          disabled={busy || locked}
          onChange={(event) => onText(event.target.value)}
        />
        <Button type="submit" size="sm" variant="secondary" disabled={busy || locked || !text.trim()}>
          Allow receiver
        </Button>
      </form>
      {webhooks.subscriptions.length > 0 && (
        <ul
          aria-label="Webhook subscriptions"
          className="flex flex-col divide-y divide-border rounded-lg border border-border"
        >
          {webhooks.subscriptions.map((subscription) => (
            <li key={subscription.id} className="flex flex-wrap items-center gap-2 px-3 py-2">
              <div className="grid min-w-0 flex-1 gap-0.5">
                <span className="text-sm break-all">
                  <span className="font-medium">{subscriptionOwner(subscription, access)}</span> · {subscription.event}{" "}
                  → {subscription.url}
                </span>
                <span className="text-sm text-secondary">{subscriptionLine(subscription, mcp.now)}</span>
              </div>
              {subscription.last_error && <Badge tone="warning">Failing</Badge>}
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                aria-label={`End the subscription to ${subscription.url}`}
                onClick={() => onEnd(subscription.id)}
              >
                End
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
