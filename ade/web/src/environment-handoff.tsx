// "Continue on another machine…" for a session's menu, and the banner of a thread that moved or is moving.
//
// `ThreadHandoffDialog` and `ThreadHandoffBanner` drive the CLI's own `/move` over one session call, `control`, and
// read only its answers: the computers it lists, its question with the commands to answer it, where the thread
// continues, or why nothing changed (environment-handoff-model.ts). They run no command of this computer and touch no
// file. `src/handoff-window.tsx` mounts both for the conversation and the environments page.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { cn } from "cn";
import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import {
  NOTHING_CHANGED,
  dialogHeader,
  handoffFlow,
  initialStep,
  modeLabel,
  resumeCommand,
  transferState,
  type FlowProps,
  type HandoffControl,
  type HandoffDestination,
  type HandoffFlow,
  type HandoffMachine,
  type HandoffStep,
  type HandoffTransfer,
} from "./environment-handoff-model";
import { EnvironmentIcon } from "./environment-icons";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

export { handoffSendBlock } from "./environment-handoff-model";

/** What the dialog's and the banner's controls do; `ThreadHandoffDialog` and `ThreadHandoffBanner` bind them to a flow. */
export type HandoffActions = {
  choose: (host: string) => void;
  move: () => void;
  /** Sends the confirm command of the server's question. */
  accept: () => void;
  /** Sends the cancel command of the server's question. */
  decline: () => void;
  addProject: (path: string) => void;
  useCheckout: (path: string) => void;
  check: () => void;
  retry: () => void;
  normal: () => void;
  back: () => void;
  /** Closes the dialog, unless the thread is moving; at the server's question its cancel command goes first. */
  close: () => void;
};

type Machines = ReadonlyArray<HandoffMachine> | undefined;
const machineOf = (machines: Machines, host: string) => machines?.find((machine) => machine.name === host);
/** This device's name for a computer the session lists, or the session's own name for it. */
const labelOf = (machines: Machines, host: string) => machineOf(machines, host)?.label || host;

function Footer({ children }: { children: ReactNode }) {
  return <div className="mt-4 flex flex-wrap items-center justify-end gap-2">{children}</div>;
}

function Status({ busy, children }: { busy?: boolean; children: string }) {
  return (
    <p role="status" className="flex items-center gap-2 text-sm text-muted">
      {busy && <Icon name="loader-circle" className="size-3.5 shrink-0 animate-spin" />}
      <span className="min-w-0">{children}</span>
    </p>
  );
}

function Resume({ destination }: { destination: HandoffDestination }) {
  return (
    <p className="text-muted">
      {"Open it from a terminal with "}
      <code className="font-mono text-xs text-foreground [overflow-wrap:anywhere]">{resumeCommand(destination)}</code>
      {"."}
    </p>
  );
}

/** Where a moved thread continues and what the other computer did with it. */
function Destination({ destination, label, open }: { destination: HandoffDestination; label: string; open: boolean }) {
  return (
    <div className="grid gap-1.5 text-muted">
      <p className="[overflow-wrap:anywhere]">
        {"Continues in "}
        <span className="font-mono text-xs text-foreground">{destination.cwd}</span>
        {` on ${label}.`}
      </p>
      {destination.scratch && <p>It has its own folder under No project there.</p>}
      {destination.detached && (
        <p>
          Its branch is in use there or it had none, so the new worktree starts without a branch, on the thread's
          commit.
        </p>
      )}
      {destination.branches && destination.branches.length > 0 && (
        <p className="[overflow-wrap:anywhere]">
          {"Its subagents' branches came along: "}
          <code className="font-mono text-xs text-foreground">{destination.branches.join(", ")}</code>
          {"."}
        </p>
      )}
      {destination.maxMode && (
        <p>{`It runs at most in ${modeLabel(destination.maxMode)} mode there until you make it a normal thread on ${label}.`}</p>
      )}
      {!open && <Resume destination={destination} />}
    </div>
  );
}

/** The computers as radios: T3 Code's "Machine to continue on", named and drawn as this device knows them. */
function MachineChoice({
  targets,
  chosen,
  machines,
  choose,
}: {
  targets: string[];
  chosen: string | null;
  machines: Machines;
  choose: (host: string) => void;
}) {
  const group = `handoff-machine-${useId()}`;
  return (
    <div role="radiogroup" aria-label="Machine to continue on" className="flex flex-col gap-3">
      {targets.map((host) => {
        const machine = machineOf(machines, host);
        return (
          <label key={host} className="flex items-start gap-2.5 text-sm">
            <input
              type="radio"
              name={group}
              value={host}
              checked={host === chosen}
              onChange={() => choose(host)}
              className="mt-0.5 size-4 shrink-0 appearance-none rounded-full border border-border-strong bg-background transition-[border-width,border-color] checked:border-[5px] checked:border-control-on checked:bg-control-glyph"
            />
            <span className="flex min-w-0 items-center gap-1.5 font-medium">
              <EnvironmentIcon name={machine?.icon ?? ""} fallback="desktop" className="size-3.5 shrink-0" />
              <span className="truncate">{machine?.label || host}</span>
            </span>
          </label>
        );
      })}
    </div>
  );
}

/** A project the other computer lacks: the folder there, to add the project at or to use as its checkout. */
function MissingProject({
  step,
  label,
  act,
}: {
  step: Extract<HandoffStep, { kind: "missing" }>;
  label: string;
  act: HandoffActions;
}) {
  const t = useTranslation();
  const [path, setPath] = useState("");
  return (
    <>
      <p role="alert" className="text-danger [overflow-wrap:anywhere]">
        {step.text}
      </p>
      <div className="mt-3">
        <Input
          type="text"
          label={`Project folder on ${label}`}
          description="Enter an absolute path on the destination computer."
          error={step.problem || undefined}
          value={path}
          onChange={(event) => setPath(event.target.value)}
          autoComplete="off"
          spellCheck={false}
        />
      </div>
      <Footer>
        <Button variant="secondary" size="sm" onClick={act.back}>
          {t("Back")}
        </Button>
        <Button variant="secondary" size="sm" disabled={!path.trim()} onClick={() => act.useCheckout(path)}>
          Use this checkout
        </Button>
        <Button size="sm" disabled={!path.trim()} onClick={() => act.addProject(path)}>
          Add project and move
        </Button>
      </Footer>
    </>
  );
}

type HandoffPanelProps = {
  step: HandoffStep;
  /** A No project thread, whose folder moves instead of a checkout. */
  scratch: boolean;
  /** Where the session runs: "local" or the computer it was opened from. */
  source: string;
  /** This window controls the session. */
  owner: boolean;
  /** The session server offers `thread_handoff` and `session_controls`. */
  capable: boolean;
  act: HandoffActions;
  machines?: ReadonlyArray<HandoffMachine>;
  /** Opens the moved thread where it continues; without it the dialog gives the terminal command. */
  open?: (destination: HandoffDestination) => void;
  /** Opens the settings where computers are added. */
  manage?: () => void;
};

/** The dialog's body for one step of the move. */
export function HandoffPanel({
  step,
  scratch,
  source,
  owner,
  capable,
  act,
  machines,
  open,
  manage,
}: HandoffPanelProps) {
  const t = useTranslation();
  const label = (host: string) => labelOf(machines, host);
  const allowed = owner && capable;
  const close = (text = t("Close"), disabled = false) => (
    <Button variant="secondary" size="sm" disabled={disabled} onClick={act.close}>
      {text}
    </Button>
  );
  switch (step.kind) {
    case "listing":
      return (
        <>
          <Status busy>Asking your computers…</Status>
          <Footer>
            {close(t("Cancel"))}
            <Button size="sm" disabled>
              Move thread
            </Button>
          </Footer>
        </>
      );
    case "pick":
      return (
        <>
          {step.targets.length > 0 ? (
            <>
              <MachineChoice targets={step.targets} chosen={step.chosen} machines={machines} choose={act.choose} />
              <p className="mt-3 text-xs text-muted">
                {scratch
                  ? "Up to 10,000 files and 50 MiB. Environment files, node_modules and private keys stay here."
                  : "Up to 50 MiB. Ignored files and private credentials stay here."}
              </p>
            </>
          ) : (
            <>
              <p className="text-muted">
                {`${step.text} `}
                {manage && (
                  <button type="button" className="text-foreground underline underline-offset-2" onClick={manage}>
                    Add one in Settings
                  </button>
                )}
              </p>
              <p className="mt-2 text-xs text-muted">
                {"Your other computers need Tailscale with your login and the agent listener, which "}
                <code className="font-mono">agent service install</code>
                {" sets up."}
              </p>
            </>
          )}
          <Footer>
            {close(t("Cancel"))}
            <Button size="sm" disabled={!step.chosen} onClick={act.move}>
              {step.chosen ? `Move to ${label(step.chosen)}` : "Move thread"}
            </Button>
          </Footer>
        </>
      );
    case "asking":
      return (
        <>
          <Status busy>
            {step.normal ? "Asking to make this a normal thread…" : `Preparing the move to ${label(step.host)}…`}
          </Status>
          <Footer>
            {close(t("Cancel"))}
            <Button size="sm" disabled>
              {step.normal ? "Make it a normal thread" : `Move to ${label(step.host)}`}
            </Button>
          </Footer>
        </>
      );
    case "confirm":
      return (
        <>
          <p className="whitespace-pre-wrap [overflow-wrap:anywhere]">{step.question}</p>
          <Footer>
            <Button variant="secondary" size="sm" onClick={act.decline}>
              {step.cancel.label}
            </Button>
            <Button size="sm" onClick={act.accept}>
              {step.accept.label}
            </Button>
          </Footer>
        </>
      );
    case "moving":
      return (
        <>
          <Status busy>{step.normal ? "Making this a normal thread…" : `Moving to ${label(step.host)}…`}</Status>
          <Footer>{close(t("Cancel"), true)}</Footer>
        </>
      );
    case "moved": {
      const { destination } = step;
      const there = label(destination.host);
      return (
        <>
          <div role="status" className="grid gap-2">
            <p className="[overflow-wrap:anywhere]">{step.text || `Moved the conversation to ${there}.`}</p>
            <Destination destination={destination} label={there} open={Boolean(open)} />
          </div>
          <Footer>
            {close(t("Done"))}
            {open && (
              <Button size="sm" onClick={() => open(destination)}>
                {`Open on ${there}`}
              </Button>
            )}
          </Footer>
        </>
      );
    }
    case "missing":
      return <MissingProject key={step.text} step={step} label={label(step.host)} act={act} />;
    case "pending": {
      const there = label(step.host);
      return (
        <>
          <div role={step.text ? "alert" : "status"} className="grid gap-1">
            <p className="[overflow-wrap:anywhere]">{step.text || `The move to ${there} is not confirmed yet.`}</p>
            {!step.text && (
              <p className="text-muted">{`Check the transfer to ask ${there} for its receipt. Nothing will be sent again.`}</p>
            )}
          </div>
          <Footer>
            {close()}
            {allowed && (
              <Button size="sm" onClick={act.check}>
                Check transfer
              </Button>
            )}
          </Footer>
        </>
      );
    }
    case "failed":
      return (
        <>
          <div role="alert" className="grid gap-1">
            <p className="whitespace-pre-wrap text-danger [overflow-wrap:anywhere]">{step.text}</p>
            <p className="text-muted">{NOTHING_CHANGED}</p>
          </div>
          <Footer>
            {close()}
            <Button size="sm" onClick={act.retry}>
              {t("Try again")}
            </Button>
          </Footer>
        </>
      );
    case "done":
      return (
        <>
          <p role="status" className="whitespace-pre-wrap [overflow-wrap:anywhere]">
            {step.text}
          </p>
          <Footer>
            {close()}
            <Button size="sm" onClick={act.retry}>
              {t("Try again")}
            </Button>
          </Footer>
        </>
      );
    case "owner":
      return (
        <>
          <p>Only the window that controls this session can move it.</p>
          <Footer>{close()}</Footer>
        </>
      );
    case "update":
      return (
        <>
          <p>{`Update Agent on ${source === "local" ? "this computer" : source} to move this thread.`}</p>
          <Footer>{close()}</Footer>
        </>
      );
    case "continues": {
      const there = label(step.destination.host);
      return (
        <>
          <div role="status" className="grid gap-1.5">
            <p>{`This thread continues on ${there}. This copy is read-only.`}</p>
            {!open && <Resume destination={step.destination} />}
          </div>
          <Footer>
            {close(t("Done"))}
            {open && (
              <Button size="sm" onClick={() => open(step.destination)}>
                {`Open on ${there}`}
              </Button>
            )}
          </Footer>
        </>
      );
    }
    case "unreadable":
      return (
        <>
          <p role="alert">This thread's transfer state is unreadable. Check the original session before continuing.</p>
          <Footer>{close()}</Footer>
        </>
      );
    case "limited":
      return (
        <>
          <div className="grid gap-1">
            <p>{`This thread was moved here with limited access. It runs at most in ${modeLabel(step.mode)} mode until you make it a normal thread.`}</p>
            <p className="text-muted">Make this a normal thread on its host before moving it again.</p>
          </div>
          <Footer>
            {close()}
            {allowed && (
              <Button size="sm" onClick={act.normal}>
                Make it a normal thread
              </Button>
            )}
          </Footer>
        </>
      );
    case "closed":
      return null;
  }
}

/** One banner above the thread, as T3 Code's thread handoff banner: an icon, what happened, and its actions. */
function Notice({
  icon,
  danger,
  alert,
  title,
  detail,
  actions,
}: {
  icon: ReactNode;
  danger?: boolean;
  alert?: boolean;
  title?: string;
  detail?: ReactNode;
  actions?: ReactNode;
}) {
  return (
    <section aria-label="Thread transfer" className="mx-auto w-full max-w-3xl px-3 pt-3">
      <div
        className={cn(
          "flex items-start gap-2.5 rounded-control border bg-surface p-3 text-sm shadow-resting",
          danger && "border-danger/32",
        )}
      >
        <span
          className={cn("flex h-5 w-4 shrink-0 items-center justify-center", danger ? "text-danger" : "text-secondary")}
        >
          {icon}
        </span>
        <div role={alert ? "alert" : "status"} className="min-w-0 flex-1">
          {title && <p className="font-medium [overflow-wrap:anywhere]">{title}</p>}
          {detail && (
            <div className={cn("text-xs text-secondary [overflow-wrap:anywhere]", title && "mt-1")}>{detail}</div>
          )}
        </div>
        {actions && <div className="flex shrink-0 flex-wrap items-center justify-end gap-1">{actions}</div>}
      </div>
    </section>
  );
}

type HandoffNoticeProps = {
  step: HandoffStep;
  owner: boolean;
  capable: boolean;
  act: HandoffActions;
  machines?: ReadonlyArray<HandoffMachine>;
  open?: (destination: HandoffDestination) => void;
};

/** The banner of a moved, moving, unreadable or limited thread, for one step of its flow. */
export function HandoffNotice({ step, owner, capable, act, machines, open }: HandoffNoticeProps) {
  const t = useTranslation();
  const label = (host: string) => labelOf(machines, host);
  const allowed = owner && capable;
  const machine = (host: string) => (
    <EnvironmentIcon name={machineOf(machines, host)?.icon ?? ""} fallback="desktop" className="size-4" />
  );
  const spinner = <Icon name="loader-circle" className="size-4 animate-spin" />;
  const action = (text: string, run: () => void) => (
    <Button variant="ghost" size="sm" onClick={run}>
      {text}
    </Button>
  );
  switch (step.kind) {
    case "continues":
    case "moved": {
      const { destination } = step;
      const there = label(destination.host);
      return (
        <Notice
          icon={machine(destination.host)}
          title={`This thread continues on ${there}`}
          detail={
            <>
              <p>This copy is read-only.</p>
              {!open && <Resume destination={destination} />}
            </>
          }
          actions={open && action(`Open on ${there}`, () => open(destination))}
        />
      );
    }
    case "pending": {
      const there = label(step.host);
      return (
        <Notice
          icon={step.text ? <Icon name="triangle-alert" className="size-4" /> : machine(step.host)}
          alert={Boolean(step.text)}
          title={`Transfer to ${there} not confirmed`}
          detail={step.text || `Check whether ${there} received it; nothing is sent again.`}
          actions={allowed && action("Check transfer", act.check)}
        />
      );
    }
    case "unreadable":
      return (
        <Notice
          icon={<Icon name="triangle-alert" className="size-4" />}
          title="This thread's transfer state is unreadable"
          detail="Check the original session before continuing."
        />
      );
    case "limited":
      return (
        <Notice
          icon={<Icon name="info" className="size-4" />}
          title="This thread was moved here with limited access"
          detail={`It runs at most in ${modeLabel(step.mode)} mode until you make it a normal thread.`}
          actions={allowed && action("Make it a normal thread", act.normal)}
        />
      );
    case "asking":
      return <Notice icon={spinner} title="Asking to make this a normal thread…" />;
    case "moving":
      return (
        <Notice
          icon={spinner}
          title={step.normal ? "Making this a normal thread…" : `Checking the transfer to ${label(step.host)}…`}
        />
      );
    case "confirm":
      return (
        <Notice
          icon={<Icon name="info" className="size-4" />}
          detail={<p className="text-sm text-foreground">{step.question}</p>}
          actions={
            <>
              {action(step.cancel.label, act.decline)}
              <Button size="sm" onClick={act.accept}>
                {step.accept.label}
              </Button>
            </>
          }
        />
      );
    case "failed":
    case "missing":
      return (
        <Notice
          icon={<Icon name="circle-alert" className="size-4" />}
          danger
          alert
          title={step.text}
          actions={action(t("Back"), act.retry)}
        />
      );
    case "done":
      return <Notice icon={<Icon name="circle-check" className="size-4" />} title={step.text} />;
    default:
      return null;
  }
}

function bind(flow: HandoffFlow, close: () => void): HandoffActions {
  return {
    choose: (host) => flow.choose(host),
    move: () => void flow.move(),
    accept: () => void flow.accept(),
    decline: () => void flow.decline(),
    addProject: (path) => void flow.addProject(path),
    useCheckout: (path) => void flow.useCheckout(path),
    check: () => void flow.check(),
    retry: () => void flow.retry(),
    normal: () => void flow.normal(),
    back: () => void flow.back(),
    close: () => {
      if (flow.dismiss()) close();
    },
  };
}

/** One flow for the life of the component; `control` is read when a command goes out, so a new one is used. */
function useHandoff(props: Omit<FlowProps, "control"> & { control: HandoffControl }) {
  const control = useRef(props.control);
  useEffect(() => {
    control.current = props.control;
  });
  const [step, setStep] = useState<HandoffStep>(() => initialStep(props));
  const [flow] = useState(() =>
    handoffFlow({ ...props, control: (text, handoff) => control.current(text, handoff) }, setStep),
  );
  return { step, flow };
}

export type ThreadHandoffDialogProps = {
  /** Where the session runs: "local" or the computer it was opened from (`SessionInfo.remote_host`). */
  source: string;
  /** A No project thread, `handoff.scratch`. */
  scratch: boolean;
  /** `SessionInfo.transfer`. */
  transfer?: HandoffTransfer | null;
  /** The session server accepted `thread_handoff` and `session_controls` from this window. */
  capable: boolean;
  /** This window controls the session. */
  owner: boolean;
  /** `(text, handoff) => sessionHandoff(session, text, handoff)`. */
  control: HandoffControl;
  /** Names and icons for the computers the session lists, from this device's environments. */
  machines?: ReadonlyArray<HandoffMachine>;
  open?: (destination: HandoffDestination) => void;
  manage?: () => void;
  close: () => void;
};

/** "Continue on another machine": the computers the session lists, its question, and where the thread went. */
export function ThreadHandoffDialog(props: ThreadHandoffDialogProps) {
  const { source, scratch, owner, capable, machines } = props;
  const latest = useRef(props);
  useEffect(() => {
    latest.current = props;
  });
  const { step, flow } = useHandoff({ ...props, surface: "dialog" });
  const act = useMemo(() => bind(flow, () => latest.current.close()), [flow]);
  useEffect(() => {
    void flow.start();
  }, [flow]);
  useEffect(() => {
    if (step.kind === "closed") latest.current.close();
  }, [step]);
  const header = dialogHeader(scratch);
  const open =
    props.open &&
    ((destination: HandoffDestination) => {
      act.close();
      latest.current.open?.(destination);
    });
  const manage =
    props.manage &&
    (() => {
      act.close();
      latest.current.manage?.();
    });
  return (
    <Dialog open onOpenChange={(shown) => !shown && act.close()}>
      <DialogPopup className="w-[min(100%-2rem,32rem)]">
        <DialogHeader title={header.title} description={header.description} />
        <DialogBody>
          <HandoffPanel
            step={step}
            scratch={scratch}
            source={source}
            owner={owner}
            capable={capable}
            act={act}
            machines={machines}
            open={open}
            manage={manage}
          />
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

export type ThreadHandoffBannerProps = {
  /** `SessionInfo.transfer`; without a moved, pending or limited state nothing renders. */
  transfer?: HandoffTransfer | null;
  capable: boolean;
  owner: boolean;
  control: HandoffControl;
  machines?: ReadonlyArray<HandoffMachine>;
  open?: (destination: HandoffDestination) => void;
};

/** The banner of a thread that moved, waits for its receipt, cannot read it, or was moved here with limited access. */
export function ThreadHandoffBanner(props: ThreadHandoffBannerProps) {
  const state = transferState(props.transfer);
  if (!state) return null;
  // A new state from the session server starts the banner over.
  return <TransferBanner key={JSON.stringify([state, props.owner, props.capable])} {...props} />;
}

function TransferBanner(props: ThreadHandoffBannerProps) {
  const { step, flow } = useHandoff({ ...props, scratch: false, surface: "banner" });
  const act = useMemo(() => bind(flow, () => {}), [flow]);
  return (
    <HandoffNotice
      step={step}
      owner={props.owner}
      capable={props.capable}
      act={act}
      machines={props.machines}
      open={props.open}
    />
  );
}
