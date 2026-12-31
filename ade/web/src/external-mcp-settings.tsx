// Settings → Sharing & access → Use Agent in another app (MCP): the wizard that hands an app this computer's MCP
// address and a one-time code, the sign-ins that wait for the owner, the tools an app gets, and webhook delivery
// (`plans/ade-t3-evidence/external-mcp.md`; EXT-01, EXT-02, EXT-03, EXT-05, EXT-06). A code lives in the wizard's
// state while it is open, and nowhere else in the page. Which apps are connected, and revoking one, is client
// access's own list: an app is a paired client there like any other.
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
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
  pairedApps,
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
  CopyRow,
  GateMessage,
  PendingList,
  ToolList,
  WebhooksPanel,
  WizardSteps,
  type Choice,
} from "./external-mcp-views";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";

export const WIZARD_TITLE = "Use Agent in another app (MCP)";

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

/** Both views the wizard and the section read, or what to show while one is missing. */
function useViews() {
  const access = useClientAccess();
  const mcp = useExternalMcp();
  const waiting =
    access.data && mcp.data ? null : access.isPending || mcp.isPending ? (
      <p role="status" className="text-sm text-secondary">
        Reading how apps reach this computer…
      </p>
    ) : (
      <p role="alert" className="text-sm break-words text-danger">
        {String(access.error ?? mcp.error)}
      </p>
    );
  return { access: access.data, mcp: mcp.data, waiting };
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
  const { access, mcp, waiting } = useViews();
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

  if (!access || !mcp) return waiting;
  const state = gate(access, mcp);
  if (state.kind !== "open") {
    return (
      <GateMessage title={state.title} lines={state.lines}>
        {state.kind === "off" && (
          <div>
            <Button variant="primary" disabled={turnOn.isPending} onClick={() => turnOn.mutate()}>
              {turnOn.isPending ? "Turning on…" : "Turn on client access"}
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
  const heading = app ? `What can ${app.name} do?` : "What can the app do?";
  // A code for another level or address is not the one to type: it is not shown, and the next one replaces it.
  const ticket =
    minted && level && reach && minted.level === level.level && minted.origin === reach.origin ? minted.ticket : null;
  const copy = async (what: string, text: string) => {
    const done = await copyText(text);
    setCopied(done ? what : "");
    setError(done ? "" : "Could not copy. Select the text and copy it yourself.");
  };
  const open = (link: string) => {
    void openLink("", link).catch((failure: unknown) => setError(`Could not open the link: ${String(failure)}`));
  };
  const handOff = async (target: McpApp) => {
    if (!reach) return;
    const action = handoffAction(target, reach.url);
    if (!action) return;
    // The app opens only once the copy landed, so it never gets an older clipboard.
    if (action.copy && !(await copyText(action.copy.text))) {
      setError("Could not copy. Use Set up another way.");
      return;
    }
    setCopied(action.copy ? (target.handoff.kind === "copy-url" ? "url" : "message") : "");
    setError("");
    open(action.link);
  };

  return (
    <div className="grid gap-4">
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
          level={level}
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
            reach && !reachProblem(app, reach) ? (
              <ApprovalCode
                level={level}
                ticket={ticket}
                used={used}
                now={now}
                pending={mint.isPending}
                error={mint.isError ? String(mint.error) : ""}
                copied={copied === "code"}
                onMint={() =>
                  mint.mutate({ label: app?.name ?? "MCP app", level, origin: reach.origin, local: reach.local })
                }
                onCopy={() => ticket && void copy("code", ticket.code)}
              />
            ) : null
          }
        />
      )}
      {step === 2 && onReview && mcp.pending.length > 0 && (
        <div className="grid gap-2">
          <h3 className="text-sm font-medium">Waiting for your approval</h3>
          <PendingList pending={mcp.pending} now={mcp.now} onReview={onReview} />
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
              Manage access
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
  return (
    <Dialog open onOpenChange={(shown) => !shown && onClose()}>
      <DialogPopup className="w-[34rem] max-w-[94vw]">
        <DialogHeader title={WIZARD_TITLE} />
        <DialogBody>
          <UseInAnotherApp onDone={onClose} onManageAccess={onManageAccess} onReview={onReview} />
        </DialogBody>
      </DialogPopup>
    </Dialog>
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

/** What the owner is told once a sign-in is answered in Agent. */
export function decidedNote(answer: "approved" | "denied"): string {
  return answer === "approved"
    ? "Approved. Go back to the browser that asked: its page continues by itself, and the app is connected once it does. Nothing is paired before that."
    : "Denied. The browser that asked sends the app back with the refusal. Nothing was paired.";
}

/** A change the owner is asked about before it is made. */
type Asked = { kind: "webhooks"; enabled: boolean };

export function ExternalMcpSettings({ onManageAccess }: { onManageAccess?: () => void }) {
  const client = useQueryClient();
  const { access, mcp, waiting } = useViews();
  const [wizard, setWizard] = useState(false);
  const [reviewing, setReviewing] = useState<string | null>(null);
  const [decided, setDecided] = useState<"approved" | "denied" | null>(null);
  const [receiver, setReceiver] = useState("");
  const [change, setChange] = useState<Asked | null>(null);
  const [copied, setCopied] = useState(false);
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

  if (!access || !mcp) return waiting;
  const state = gate(access, mcp);
  const own = reaches(access).find((reach) => reach.local);
  const apps = pairedApps(access);
  const reviewed = mcp.pending.find((pending) => pending.id === reviewing);
  const locked = mcp.problem !== "";
  const review = (request: string) => {
    setWizard(false);
    setDecided(null);
    setReviewing(request);
  };

  return (
    <section aria-label="Use Agent in another app" className="flex flex-col gap-5">
      {error && (
        <p role="alert" className="text-sm break-words text-danger">
          {error}
        </p>
      )}
      <div id="mcp-url" tabIndex={-1} className="flex flex-col gap-2 outline-none">
        <div className="flex flex-wrap items-center gap-2">
          <h3 className="flex-1 text-sm font-medium">{WIZARD_TITLE}</h3>
          <Button size="sm" variant="primary" onClick={() => setWizard(true)}>
            Connect an app
          </Button>
        </div>
        <p className="text-sm text-secondary">
          An app that speaks MCP, such as an assistant or another agent, can list, read, start and steer this computer's
          threads through client access. Each app signs in with a one-time code you make here, or with your approval in
          Agent, and holds only what you gave it. Agent opens no tunnel: an app reaches this computer under its own
          address, or one you routed to it.
        </p>
        {mcp.problem && (
          <AlertRoot tone="danger">
            <AlertIcon />
            <AlertContent>
              <AlertTitle>Agent cannot use its MCP settings</AlertTitle>
              <AlertDescription>{mcp.problem}</AlertDescription>
            </AlertContent>
          </AlertRoot>
        )}
        {state.kind === "open" && own ? (
          <div className="grid gap-1">
            <CopyRow
              label="MCP URL"
              value={own.url}
              copied={copied}
              onCopy={() =>
                void copyText(own.url).then((done) => {
                  setCopied(done);
                  setError(done ? "" : "Could not copy. Select the text and copy it yourself.");
                })
              }
            />
            <p className="text-sm text-secondary">
              For an app on this computer. Under an address listed in “Reachable at”, the URL is that address followed
              by /mcp.
            </p>
          </div>
        ) : (
          state.kind !== "open" &&
          state.kind !== "problem" && <p className="text-sm text-secondary">{state.title}: no app can connect now.</p>
        )}
        <p className="text-sm text-secondary">
          {apps.length === 0
            ? "No app is connected."
            : apps.length === 1
              ? "1 app is connected. It is listed under Authorized clients, marked agent, where you revoke it."
              : `${apps.length} apps are connected. They are listed under Authorized clients, marked agent, where you revoke one.`}
        </p>
      </div>

      {mcp.pending.length > 0 && (
        <div className="flex flex-col gap-2">
          <h3 className="text-sm font-medium">Waiting for your approval</h3>
          <PendingList pending={mcp.pending} now={mcp.now} onReview={review} />
          <p className="text-sm text-secondary">
            A sign-in waits {mcp.pending_minutes} minutes. It can also be approved on the page the app opened, with a
            code.
          </p>
        </div>
      )}

      <details className="text-sm">
        <summary className="cursor-pointer font-medium">What an app can do</summary>
        <div className="mt-2 grid gap-3">
          <ToolList groups={toolGroups(mcp, access.scopes)} />
          <p className="text-secondary">
            Events an app can follow: {mcp.events.join(", ")}. An event says that a thread finished, needs input or got
            its answer, never what was said.
            {mcp.feeds + mcp.streams > 0 ? ` Open now: ${mcp.feeds} event feeds, ${mcp.streams} streams.` : ""}
          </p>
        </div>
      </details>

      <div className="flex flex-col gap-2">
        <h3 className="text-sm font-medium">Event webhooks</h3>
        <WebhooksPanel
          mcp={mcp}
          access={access}
          text={receiver}
          busy={edit.isPending}
          locked={locked}
          onToggle={(enabled) => setChange({ kind: "webhooks", enabled })}
          onText={setReceiver}
          onAllow={() =>
            edit.mutate(() => externalMcpAllowWebhookOrigin(receiver), { onSuccess: () => setReceiver("") })
          }
          onForget={(origin) => edit.mutate(() => externalMcpForgetWebhookOrigin(origin))}
          onEnd={(id) => edit.mutate(() => externalMcpEndSubscription(id))}
        />
      </div>

      {wizard && (
        <UseInAnotherAppDialog
          onClose={() => setWizard(false)}
          onReview={review}
          onManageAccess={
            onManageAccess &&
            (() => {
              setWizard(false);
              onManageAccess();
            })
          }
        />
      )}
      {reviewing !== null && (
        <Dialog open onOpenChange={(shown) => !shown && setReviewing(null)}>
          <DialogPopup className="w-[32rem] max-w-[94vw]">
            <DialogHeader title="Agent sign-in" />
            <DialogBody>
              {decided ? (
                <Decided answer={decided} onDone={() => setReviewing(null)} />
              ) : reviewed ? (
                <ApprovalFlow key={reviewed.id} pending={reviewed} mcp={mcp} onDecided={setDecided} />
              ) : (
                <Decided answer={null} onDone={() => setReviewing(null)} />
              )}
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
      {change && (
        <Dialog open onOpenChange={(shown) => !shown && !edit.isPending && setChange(null)}>
          <DialogPopup className="w-[30rem] max-w-[94vw]">
            <DialogHeader title={change.enabled ? "Send events to webhooks?" : "Stop sending events to webhooks?"} />
            <DialogBody>
              <Confirm
                note={webhookSwitchNote(mcp, change.enabled)}
                action={edit.isPending ? "Working…" : change.enabled ? "Turn on" : "Turn off"}
                danger={!change.enabled}
                busy={edit.isPending}
                error=""
                onConfirm={() =>
                  edit.mutate(() => externalMcpSetWebhooks(change.enabled), { onSettled: () => setChange(null) })
                }
                onCancel={() => setChange(null)}
              />
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
    </section>
  );
}

/** How a reviewed sign-in ended: answered here, or over before the owner answered. */
export function Decided({ answer, onDone }: { answer: "approved" | "denied" | null; onDone: () => void }) {
  const t = useTranslation();
  return (
    <div className="grid gap-4">
      <p role="status" className="text-sm">
        {answer
          ? decidedNote(answer)
          : "This sign-in is over: it was answered on the page the app opened, or its time ran out. Nothing is left to approve."}
      </p>
      <div className="flex justify-end">
        <Button variant="primary" onClick={onDone}>
          {t("Done")}
        </Button>
      </div>
    </div>
  );
}
