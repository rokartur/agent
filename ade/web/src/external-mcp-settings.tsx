// "Use Agent in another app (MCP)" (`plans/ade-t3-evidence/external-mcp.md`): the wizard that hands an app this
// computer's MCP address and a one-time code, and the parts of Settings → Sharing & access about it: the sign-ins that
// wait for the owner, the MCP URL, the tools an app gets, and webhook delivery. A code lives in the wizard's state
// while it is open, and nowhere else in the page. Which apps are connected, and revoking one, is client access's own
// list: an app is a paired client there like any other.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { brands } from "./brands";
import {
  CLIENT_ACCESS_QUERY,
  clientAccessCancelPairing,
  clientAccessEnable,
  useClientAccess,
  type PairingTicket,
} from "./client-access-ipc";
import { Confirm } from "./client-access-views";
import {
  EXTERNAL_MCP_QUERY,
  externalMcpAllowWebhookOrigin,
  externalMcpApprove,
  externalMcpDeny,
  externalMcpEndSubscription,
  externalMcpForgetWebhookOrigin,
  externalMcpPair,
  externalMcpSetWebhooks,
  useExternalMcp,
  type ExternalMcpView,
  type LevelView,
  type PendingView,
} from "./external-mcp-ipc";
import {
  ARM_DELAY_MS,
  gate,
  handoffAction,
  reachProblem,
  reaches,
  startingReach,
  toolGroups,
  webhookSwitchNote,
  type McpApp,
} from "./external-mcp-model";
import {
  AccessStep,
  AppStep,
  ApprovalCard,
  ApprovalCode,
  ConnectStep,
  GateMessage,
  PendingList,
  ToolList,
  WebhookRows,
  WizardSteps,
  type Choice,
} from "./external-mcp-views";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";

export const WIZARD_TITLE = msg("Use Agent in another app (MCP)");

/** The time, read again every second while `ticking`: a code's time left counts down with it. */
function useNow(ticking: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!ticking) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [ticking]);
  return now;
}

/** False for a moment after `key` shows up, so a click meant for what was there before approves nothing. */
function useArmed(key: string): boolean {
  const [armed, setArmed] = useState("");
  useEffect(() => {
    const timer = window.setTimeout(() => setArmed(key), ARM_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [key]);
  return armed === key;
}

async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** A code the wizard made: for which level and which address. Another level or address needs another code. */
type Minted = { ticket: PairingTicket; level: string; origin: string };

/** The wizard: App, Access, Connect. `onDone` closes it, `onManageAccess` opens the list of connected clients, and
 * `onReview` opens a sign-in that waits: with it the Connect step lists the ones that do. */
export function UseInAnotherApp({
  onDone,
  onManageAccess,
  onReview,
}: {
  onDone: () => void;
  onManageAccess?: () => void;
  onReview?: (request: string) => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const accessState = useClientAccess();
  const mcpState = useExternalMcp();
  const access = accessState.data;
  const mcp = mcpState.data;
  const [step, setStep] = useState(0);
  const [choice, setChoice] = useState<Choice | null>(null);
  const [picked, setPicked] = useState<LevelView["level"] | null>(null);
  const [origin, setOrigin] = useState<string | null>(null);
  const [anotherWay, setAnotherWay] = useState(false);
  const [copied, setCopied] = useState("");
  const [error, setError] = useState("");
  const [minted, setMinted] = useState<Minted | null>(null);
  const now = useNow(minted !== null);
  // The code counts as gone only after client access listed it once: its list is read a moment after the code is made.
  const [listedOnce, setListedOnce] = useState<string | null>(null);
  const mintedId = minted?.ticket.id ?? null;
  const listed = mintedId !== null && (access?.pairings.some((pairing) => pairing.id === mintedId) ?? false);
  useEffect(() => {
    if (listed) setListedOnce(mintedId);
  }, [listed, mintedId]);
  const used = mintedId !== null && listedOnce === mintedId && !listed;
  const turnOn = useMutation({
    mutationFn: () => clientAccessEnable(true),
    onSuccess: (view) => client.setQueryData(CLIENT_ACCESS_QUERY, view),
    onSettled: () => void client.invalidateQueries({ queryKey: CLIENT_ACCESS_QUERY }),
  });
  const mint = useMutation({
    mutationFn: async (asked: { label: string; level: LevelView; origin: string; local: boolean }) => {
      // The code shown is the only one that works: an earlier one, for another level or address, is cancelled.
      if (minted) await clientAccessCancelPairing(minted.ticket.id).catch(() => undefined);
      const ticket = await externalMcpPair(asked.label, asked.level.level, asked.local ? null : asked.origin);
      return { ticket, level: asked.level.level, origin: asked.origin };
    },
    onSuccess: (made) => {
      setMinted(made);
      setCopied("");
    },
    onSettled: () => void client.invalidateQueries({ queryKey: CLIENT_ACCESS_QUERY }),
  });

  if (!access || !mcp)
    return accessState.isPending || mcpState.isPending ? (
      <p role="status" className="text-sm text-muted">
        {t("Reading client access…")}
      </p>
    ) : (
      <p role="alert" className="text-sm break-words text-danger">
        {String(accessState.error ?? mcpState.error)}
      </p>
    );
  const state = gate(access, mcp);
  if (state.kind !== "open") {
    return (
      <GateMessage title={t(state.title)} lines={state.lines.map((line) => t(line))}>
        {state.kind === "off" && (
          <div>
            <Button variant="primary" disabled={turnOn.isPending} onClick={() => turnOn.mutate()}>
              {turnOn.isPending ? t("Turning on…") : t("Turn on client access")}
            </Button>
          </div>
        )}
        {turnOn.isError && (
          <p role="alert" className="text-sm break-words text-danger">
            {String(turnOn.error)}
          </p>
        )}
      </GateMessage>
    );
  }

  const levels = mcp.levels;
  const level = levels.find((option) => option.level === picked) ?? levels[0] ?? null;
  const app = choice === null || choice === "other" ? null : choice;
  const list = reaches(access);
  const reach = list.find((option) => option.origin === origin && option.usable) ?? startingReach(list, app);
  const heading = app ? t("What can {name} do?", { name: app.name }) : t("What can the app do?");
  // A code for another level or address is not the one to type: it is not shown, and the next one replaces it.
  const ticket =
    minted && level && reach && minted.level === level.level && minted.origin === reach.origin ? minted.ticket : null;
  const copy = async (what: string, text: string) => {
    const done = await copyText(text);
    setCopied(done ? what : "");
    setError(done ? "" : t("Could not copy. Select the text and copy it yourself."));
  };
  const open = (link: string) => {
    void openLink("", link).catch((failure: unknown) =>
      setError(t("Could not open the link: {error}", { error: String(failure) })),
    );
  };
  const handOff = async (target: McpApp) => {
    if (!reach) return;
    const action = handoffAction(target, reach.url, t);
    if (!action) return;
    // The app opens only once the copy landed, so it never gets an older clipboard.
    if (action.copy && !(await copyText(action.copy))) {
      setError(`${t("Could not copy")}. ${t("Use Set up another way.")}`);
      return;
    }
    setCopied(action.copy ? (target.handoff.kind === "copy-url" ? "url" : "message") : "");
    setError("");
    open(action.link);
  };

  return (
    <div className="grid gap-5">
      <WizardSteps current={step} onStep={setStep} />
      {step === 0 && <AppStep choice={choice} marks={brands} onChoose={setChoice} />}
      {step === 1 && (
        <AccessStep
          heading={heading}
          levels={levels}
          level={level}
          mcp={mcp}
          onLevel={(next) => setPicked(next.level)}
        />
      )}
      {step === 2 && choice !== null && level !== null && (
        <ConnectStep
          choice={choice}
          idleDays={access.idle_days}
          reaches={list}
          reach={reach}
          anotherWay={anotherWay}
          copied={copied}
          onReach={(next) => setOrigin(next.origin)}
          onAnotherWay={setAnotherWay}
          onCopy={(what, text) => void copy(what, text)}
          onOpen={open}
          onHandOff={(target) => void handOff(target)}
          code={
            reach && !reachProblem(app, reach, t) ? (
              <ApprovalCode
                level={level}
                ticket={ticket}
                used={used}
                now={now}
                pending={mint.isPending}
                error={mint.isError ? String(mint.error) : ""}
                copied={copied === "code"}
                onMint={() =>
                  mint.mutate({ label: app?.name ?? t("MCP app"), level, origin: reach.origin, local: reach.local })
                }
                onCopy={() => ticket && void copy("code", ticket.code)}
              />
            ) : null
          }
        />
      )}
      {step === 2 && onReview && mcp.pending.length > 0 && (
        <div className="grid gap-2">
          <h3 className="text-sm font-medium">{t("Waiting for your approval")}</h3>
          <div className="rounded-control border border-border">
            <PendingList pending={mcp.pending} now={mcp.now} onReview={onReview} />
          </div>
        </div>
      )}
      {error && (
        <p role="alert" className="text-sm break-words text-danger">
          {error}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <div className="flex-1">
          {step === 2 && onManageAccess && (
            <Button variant="ghost" onClick={onManageAccess}>
              {t("Manage access")}
            </Button>
          )}
        </div>
        {step === 1 && (
          <Button variant="secondary" onClick={() => setStep(0)}>
            {t("Back")}
          </Button>
        )}
        {step === 2 ? (
          <Button variant="primary" onClick={onDone}>
            {t("Done")}
          </Button>
        ) : (
          <Button
            variant="primary"
            disabled={step === 0 ? choice === null : level === null}
            onClick={() => {
              setAnotherWay(choice === "other");
              setStep(step + 1);
            }}
          >
            {t("Next")}
          </Button>
        )}
      </div>
    </div>
  );
}

/** The wizard in a dialog, as Settings and the command palette open it. */
export function UseInAnotherAppDialog({
  onClose,
  onManageAccess,
  onReview,
}: {
  onClose: () => void;
  onManageAccess?: () => void;
  onReview?: (request: string) => void;
}) {
  const t = useTranslation();
  return (
    <Dialog open onOpenChange={(shown) => !shown && onClose()}>
      <DialogPopup className="w-[36rem] max-w-[94vw]">
        <DialogHeader title={t(WIZARD_TITLE)} />
        <DialogBody>
          <UseInAnotherApp onDone={onClose} onManageAccess={onManageAccess} onReview={onReview} />
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** The button over the list of clients that opens the wizard, and the review of a sign-in the wizard lists. */
export function UseInAnotherAppButton() {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const [reviewing, setReviewing] = useState<string | null>(null);
  return (
    <>
      <Button
        size="sm"
        variant="secondary"
        className="pointer-fine:min-h-6! px-2 text-xs"
        onClick={() => setOpen(true)}
      >
        <Icon name="plug" className="size-3.5" />
        {t("Use in another app (MCP)")}
      </Button>
      {open && (
        <UseInAnotherAppDialog
          onClose={() => setOpen(false)}
          onManageAccess={() => setOpen(false)}
          onReview={(request) => {
            setOpen(false);
            setReviewing(request);
          }}
        />
      )}
      {reviewing !== null && <ReviewSignIn request={reviewing} onClose={() => setReviewing(null)} />}
    </>
  );
}

/** One sign-in that waits, with the owner's choice and the two answers. `onDecided` gets how it ended. */
export function ApprovalFlow({
  pending,
  mcp,
  onDecided,
}: {
  pending: PendingView;
  mcp: ExternalMcpView;
  onDecided: (answer: "approved" | "denied") => void;
}) {
  const client = useQueryClient();
  const levels = mcp.levels;
  const [picked, setPicked] = useState<LevelView["level"] | null>(null);
  const level = levels.find((option) => option.level === picked) ?? null;
  const armed = useArmed(pending.id);
  const answer = useMutation({
    mutationFn: (decision: "approve" | "deny") =>
      decision === "approve" && level ? externalMcpApprove(pending.id, level.level) : externalMcpDeny(pending.id),
    onSuccess: (view, decision) => {
      client.setQueryData(EXTERNAL_MCP_QUERY, view);
      onDecided(decision === "approve" ? "approved" : "denied");
    },
    // A sign-in that ended meanwhile is gone from the list: the view says so.
    onError: () => void client.invalidateQueries({ queryKey: EXTERNAL_MCP_QUERY }),
    onSettled: () => void client.invalidateQueries({ queryKey: CLIENT_ACCESS_QUERY }),
  });
  return (
    <ApprovalCard
      pending={pending}
      levels={levels}
      level={level}
      now={mcp.now}
      armed={armed}
      busy={answer.isPending ? (answer.variables ?? null) : null}
      error={answer.isError ? String(answer.error) : ""}
      onLevel={(next) => setPicked(next.level)}
      onApprove={() => answer.mutate("approve")}
      onDeny={() => answer.mutate("deny")}
    />
  );
}

/** How a reviewed sign-in ended: answered here, or over before the owner answered. */
export function Decided({ answer, onDone }: { answer: "approved" | "denied" | null; onDone: () => void }) {
  const t = useTranslation();
  return (
    <div className="grid gap-4">
      <p role="status" className="text-sm">
        {answer === "approved"
          ? t(
              "Approved. Go back to the browser that asked: its page continues by itself, and the app is connected once it does. Nothing is paired before that.",
            )
          : answer === "denied"
            ? t("Denied. The browser that asked sends the app back with the refusal. Nothing was paired.")
            : t(
                "This sign-in is over: it was answered on the page the app opened, or its time ran out. Nothing is left to approve.",
              )}
      </p>
      <div className="flex justify-end">
        <Button variant="primary" onClick={onDone}>
          {t("Done")}
        </Button>
      </div>
    </div>
  );
}

function ReviewSignIn({ request, onClose }: { request: string; onClose: () => void }) {
  const t = useTranslation();
  const mcp = useExternalMcp().data;
  const [decided, setDecided] = useState<"approved" | "denied" | null>(null);
  const pending = mcp?.pending.find((waiting) => waiting.id === request);
  return (
    <Dialog open onOpenChange={(shown) => !shown && onClose()}>
      <DialogPopup className="w-[32rem] max-w-[94vw]">
        <DialogHeader title={t("Agent sign-in")} />
        <DialogBody>
          {mcp && pending && !decided ? (
            <ApprovalFlow pending={pending} mcp={mcp} onDecided={setDecided} />
          ) : (
            <Decided answer={decided} onDone={onClose} />
          )}
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** The sign-ins that wait for the owner, over the rest of Sharing & access. Nothing while none does. */
export function PendingSignIns() {
  const t = useTranslation();
  const mcp = useExternalMcp().data;
  const [reviewing, setReviewing] = useState<string | null>(null);
  if (!mcp || (mcp.pending.length === 0 && reviewing === null)) return null;
  return (
    <>
      {mcp.pending.length > 0 && (
        <SettingsSection
          id="pending-sign-ins"
          title={t("Waiting for your approval")}
          description={t(
            "A sign-in waits {minutes} minutes. It can also be approved on the page the app opened, with a code.",
            { minutes: mcp.pending_minutes },
          )}
        >
          <SettingsGroup>
            <PendingList pending={mcp.pending} now={mcp.now} onReview={setReviewing} />
          </SettingsGroup>
        </SettingsSection>
      )}
      {reviewing !== null && <ReviewSignIn key={reviewing} request={reviewing} onClose={() => setReviewing(null)} />}
    </>
  );
}

/** The MCP URL of this computer, and what an app that signs in may do. */
export function McpRows() {
  const t = useTranslation();
  const access = useClientAccess().data;
  const mcp = useExternalMcp().data;
  const [copied, setCopied] = useState<"" | "done" | "failed">("");
  if (!access || !mcp) return null;
  const state = gate(access, mcp);
  const own = state.kind === "open" ? reaches(access).find((reach) => reach.local) : undefined;
  return (
    <>
      <SettingsRow
        id="mcp-url"
        title={t("MCP URL")}
        description={
          own
            ? t("Give this URL to an agent running on this machine: {url}", { url: own.url })
            : t("An app that speaks MCP can list, read, start and steer this computer's threads.")
        }
        status={
          state.kind === "problem" ? (
            <span role="alert" className="text-danger">
              {t(state.title)}. {mcp.problem}
            </span>
          ) : state.kind !== "open" ? (
            t("{reason}: no app can connect now.", { reason: t(state.title) })
          ) : copied === "failed" ? (
            <span role="alert" className="text-danger">
              {t("Could not copy. Select the text and copy it yourself.")}
            </span>
          ) : (
            access.addresses.length > 0 &&
            t("Under an address devices reach, the URL is that address followed by /mcp.")
          )
        }
        control={
          own && (
            <Button
              size="sm"
              variant="secondary"
              onClick={() => void copyText(own.url).then((done) => setCopied(done ? "done" : "failed"))}
            >
              {copied === "done" ? t("Copied") : t("Copy")}
            </Button>
          )
        }
      />
      <details id="mcp-tools" className="group px-4 py-3">
        <summary className="flex cursor-pointer list-none items-center gap-1.5 rounded-sm text-sm font-medium outline-none focus-visible:outline-2 focus-visible:outline-accent [&::-webkit-details-marker]:hidden">
          {t("What an app can do")}
          <Icon
            name="chevron-right"
            className="size-3.5 text-muted group-open:rotate-90 motion-safe:transition-transform"
          />
        </summary>
        <div className="mt-3 grid gap-3">
          <ToolList groups={toolGroups(mcp, access.scopes)} />
          <p className="text-xs text-muted">
            {t(
              "Events an app can follow: {events}. An event says that a thread finished, needs input or got its answer, never what was said.",
              { events: mcp.events.join(", ") },
            )}
            {mcp.feeds + mcp.streams > 0 &&
              ` ${t("Open now: {feeds} event feeds, {streams} streams.", { feeds: mcp.feeds, streams: mcp.streams })}`}
          </p>
        </div>
      </details>
    </>
  );
}

export function WebhooksSection() {
  const t = useTranslation();
  const client = useQueryClient();
  const access = useClientAccess().data;
  const mcp = useExternalMcp().data;
  const [receiver, setReceiver] = useState("");
  /** What the switch was moved to, while the owner is asked about it. */
  const [asked, setAsked] = useState<boolean | null>(null);
  const [error, setError] = useState("");
  const edit = useMutation({
    mutationFn: (work: () => Promise<ExternalMcpView>) => work(),
    onSuccess: (view) => {
      client.setQueryData(EXTERNAL_MCP_QUERY, view);
      setError("");
    },
    onError: (failure) => {
      setError(String(failure));
      void client.invalidateQueries({ queryKey: EXTERNAL_MCP_QUERY });
    },
  });
  if (!access || !mcp) return null;
  return (
    <SettingsSection id="webhooks" title={t("Event webhooks")}>
      {error && (
        <p role="alert" className="settings-alert">
          {error}
        </p>
      )}
      <SettingsGroup>
        <WebhookRows
          mcp={mcp}
          access={access}
          text={receiver}
          busy={edit.isPending}
          locked={mcp.problem !== ""}
          onToggle={setAsked}
          onText={setReceiver}
          onAllow={() =>
            edit.mutate(() => externalMcpAllowWebhookOrigin(receiver), { onSuccess: () => setReceiver("") })
          }
          onForget={(origin) => edit.mutate(() => externalMcpForgetWebhookOrigin(origin))}
          onEnd={(id) => edit.mutate(() => externalMcpEndSubscription(id))}
        />
      </SettingsGroup>
      {asked !== null && (
        <Dialog open onOpenChange={(shown) => !shown && !edit.isPending && setAsked(null)}>
          <DialogPopup className="w-[30rem] max-w-[94vw]">
            <DialogHeader title={asked ? t("Send events to webhooks?") : t("Stop sending events to webhooks?")} />
            <DialogBody>
              <Confirm
                note={webhookSwitchNote(mcp, asked, t)}
                action={edit.isPending ? t("Working…") : asked ? t("Turn on") : t("Turn off")}
                danger={!asked}
                busy={edit.isPending}
                error=""
                onConfirm={() => edit.mutate(() => externalMcpSetWebhooks(asked), { onSettled: () => setAsked(null) })}
                onCancel={() => setAsked(null)}
              />
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
    </SettingsSection>
  );
}
