// The update pill at the bottom of the sidebar, beside the bell (T3 Code's SidebarUpdatePill): it shows only when an
// update needs the user, of this app or one already known for another computer or a provider CLI, opens a popover with
// the release notes, the progress and the one action that fits, and counts down a restart that Later stops. Mounting it
// also tells the app its window is up after an update. While a command runs its buttons wait, and the state shown is
// the newest Rust sent, whichever of answer and event came last.
import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { skipToken, useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import { useEffect, useRef, useState } from "react";
import { environmentsView } from "./environment-ipc";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { knownElsewhere, type ProviderRelease } from "./update-everything";
import { openUpdateEverything } from "./update-everything-dialog";
import {
  cancelUpdate,
  confirmLaunch,
  downloadUpdate,
  errorText,
  installUpdate,
  useUpdateState,
  type UpdateState,
} from "./update-ipc";
import { ACTION_LABELS, countdownLabel, pillView, RESTART_DELAY, type PillAction, type PillView } from "./update-model";

const TONE: Record<PillView["tone"], string> = {
  progress: "text-secondary",
  ready: "text-foreground",
  warning: "text-warning",
  error: "text-danger",
};

const TONE_ICON = {
  progress: "loader-circle",
  ready: "arrow-down",
  warning: "triangle-alert",
  error: "circle-alert",
} as const;

export function UpdatePill({ prepareRestart }: { prepareRestart: () => Promise<void> }) {
  const [state, apply] = useUpdateState();
  const [dismissed, setDismissed] = useState<string | null>(null);
  const [countdown, setCountdown] = useState<number | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const confirmed = useRef(false);
  const restarting = useRef(false);
  const downloaded = state?.downloaded_version ?? null;

  useEffect(() => {
    if (confirmed.current) return;
    confirmed.current = true;
    void confirmLaunch()
      .then(apply)
      .catch((error) => setFailure(errorText(error)));
  }, [apply]);

  // A download that went away, refused or dropped by a channel switch, has nothing left to restart into.
  useEffect(() => {
    if (downloaded === null) setCountdown(null);
  }, [downloaded]);

  useEffect(() => {
    if (countdown === null) return;
    if (countdown <= 0) {
      // Once per countdown, whatever renders while the install runs.
      if (restarting.current) return;
      restarting.current = true;
      setPending(true);
      void prepareRestart()
        .then(installUpdate)
        .catch((error) => {
          restarting.current = false;
          setPending(false);
          setCountdown(null);
          setFailure(errorText(error));
        });
      return;
    }
    const timer = setTimeout(() => setCountdown(countdown - 1), 1000);
    return () => clearTimeout(timer);
  }, [countdown, prepareRestart]);

  /** One command at a time: its answer applies only when newer than what the events already showed. */
  const call = async (command: () => Promise<UpdateState>) => {
    setPending(true);
    try {
      apply(await command());
    } catch (error) {
      setFailure(errorText(error));
    } finally {
      setPending(false);
    }
  };

  const act = async (action: PillAction | "later" | "now") => {
    if (pending) return;
    setFailure(null);
    if (action === "download" || action === "retry") await call(downloadUpdate);
    else if (action === "cancel") await call(cancelUpdate);
    else if (action === "restart") setCountdown(RESTART_DELAY);
    else if (action === "later") setCountdown(null);
    else if (action === "now") setCountdown(0);
    else if (action === "dismiss") setDismissed(state?.message ?? null);
  };

  const t = useTranslation();
  // Both are answers already here: the first reads two local files, the second is what a provider check left.
  const environments = useQuery({ queryKey: ["environments"], queryFn: environmentsView, retry: false });
  const providers = useQuery<ProviderRelease[]>({ queryKey: ["provider-releases"], queryFn: skipToken });
  const elsewhere: PillView | null = knownElsewhere(environments.data, providers.data, Date.now())
    ? {
        tone: "ready",
        label: t("Update"),
        title: t("Updates are available"),
        detail: t("For the CLIs here or agent on another computer."),
        primary: null,
        percent: null,
      }
    : null;
  const view = pillView(state, dismissed) ?? elsewhere;
  if (!view || !state) return null;
  return (
    <UpdatePillFace
      state={state}
      view={view}
      countdown={countdown}
      failure={failure}
      pending={pending}
      onAction={act}
    />
  );
}

type FaceProps = {
  state: UpdateState;
  view: PillView;
  countdown: number | null;
  failure: string | null;
  /** A command runs: the buttons wait for its answer. */
  pending: boolean;
  onAction: (action: PillAction | "later" | "now") => void;
};

/** The pill and its popover for one state, without the app around it. */
export function UpdatePillFace(props: FaceProps) {
  const { view, countdown } = props;
  const [open, setOpen] = useState(false);
  const label = countdown === null ? view.label : `${Math.max(countdown, 0)}s`;
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        aria-label={`${view.title}${countdown === null ? "" : `, ${countdownLabel(countdown)}`}`}
        title={view.title}
        data-testid="update-pill"
        className={cn(
          "flex h-7 items-center gap-1 rounded-lg px-1.5 text-xs hover:bg-surface-muted hover:text-foreground",
          TONE[view.tone],
        )}
      >
        <Icon
          name={TONE_ICON[view.tone]}
          className={cn(view.tone === "progress" && "animate-spin motion-reduce:animate-none")}
        />
        <span>{label}</span>
      </PopoverTrigger>
      <PopoverContent>
        <UpdatePanel
          {...props}
          onEverything={() => {
            // Its window is modal: the popover would stay open under it.
            setOpen(false);
            openUpdateEverything();
          }}
        />
      </PopoverContent>
    </Popover>
  );
}

/** The popover's content: what happens, the progress, the notes and the one action that fits. */
export function UpdatePanel({
  state,
  view,
  countdown,
  failure,
  pending,
  onAction,
  onEverything,
}: FaceProps & { onEverything: () => void }) {
  const t = useTranslation();
  return (
    <section aria-label={t("Agent update")} className="flex w-80 flex-col gap-2 p-1">
      <h2 className="text-sm font-medium">{view.title}</h2>
      {view.detail && <p className="text-xs whitespace-pre-wrap text-secondary">{view.detail}</p>}
      {failure && (
        <p role="alert" className="text-xs text-danger">
          {failure}
        </p>
      )}
      {view.percent !== null && (
        <div
          role="progressbar"
          aria-label={t("Download")}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={view.percent}
          className="h-1 overflow-hidden rounded-full bg-surface-muted"
        >
          <div
            className="h-full bg-foreground transition-[width] motion-reduce:transition-none"
            style={{ width: `${view.percent}%` }}
          />
        </div>
      )}
      <ReleaseNotes state={state} />
      <div className="flex justify-end gap-1.5">
        {countdown !== null ? (
          <>
            <span aria-live="polite" className="mr-auto self-center text-xs text-secondary">
              {countdownLabel(countdown)}
            </span>
            <Button size="sm" variant="ghost" disabled={pending} onClick={() => onAction("later")}>
              {t("Later")}
            </Button>
            <Button size="sm" disabled={pending} onClick={() => onAction("now")}>
              {t("Restart now")}
            </Button>
          </>
        ) : (
          <>
            {view.tone !== "progress" && view.primary !== "dismiss" && (
              <Button size="sm" variant={view.primary ? "ghost" : undefined} disabled={pending} onClick={onEverything}>
                {t("Update everything…")}
              </Button>
            )}
            {view.primary && (
              <Button
                size="sm"
                variant={view.primary === "cancel" || view.primary === "dismiss" ? "ghost" : undefined}
                disabled={pending}
                onClick={() => onAction(view.primary!)}
              >
                {ACTION_LABELS[view.primary]}
              </Button>
            )}
          </>
        )}
      </div>
    </section>
  );
}

function ReleaseNotes({ state }: { state: UpdateState }) {
  const t = useTranslation();
  if (state.release_notes.length === 0) return null;
  return (
    <div
      aria-label={t("Release notes")}
      role="region"
      className="flex max-h-60 flex-col gap-2 overflow-y-auto border-t border-border pt-2"
    >
      {state.release_notes.map((note) => (
        <article key={note.version}>
          <h3 className="text-xs font-medium">
            {t("Agent")} {note.version}
          </h3>
          <p className="text-xs whitespace-pre-wrap text-secondary">{note.body || t("No notes for this release.")}</p>
        </article>
      ))}
      {state.omitted_release_count > 0 && (
        <p className="text-xs text-secondary">
          And {state.omitted_release_count} earlier {state.omitted_release_count === 1 ? "release" : "releases"}.
        </p>
      )}
    </div>
  );
}
