// The buttons that send, after T3 Code's `ComposerPrimaryActions.tsx` at 3f4e5a2: one square button whose action is
// what the composer would do now (send, steer, queue, stop, resume, update a queued message), a Stop beside it while
// a turn runs and there is a message to send, and the served session's explicit Queue and Steer.
import { Button as PlainButton } from "@rokartur/ui/button";
import { Button, KbdGroup, usePromptInput } from "@rokartur/ui/prompt-input";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { useRef, useState, type ComponentProps, type MouseEvent, type ReactNode } from "react";
import type { IconName } from "../icons";
import type { PrimaryKind } from "./composer-send";
import { expandPastes, pastesOf } from "./composer-pastes";
import { Icon, ToolbarGlyph } from "./icon";
import { useTranslation } from "./internationalization";
import { sessionAction } from "./ipc";
import { isCommand } from "./prompt-routing";

const ICONS: Partial<Record<PrimaryKind, IconName>> = {
  update: "check",
  stop: "square",
  resume: "play",
  steer: "arrow-up",
  queue: "arrow-up",
  send: "arrow-up",
};

type Props = {
  action: { kind: PrimaryKind; label: string };
  /** A turn runs, or a message is on its way. */
  working: boolean;
  /** What the button says under the pointer, when it is more than its name. */
  hint?: ReactNode;
  /** The key that does what the button does. */
  shortcut?: string;
  /** A click on Send, Steer or Queue; `alternate` with the command key held, during a turn. */
  onSend: (alternate: boolean) => void;
  onStop: () => void;
  onResume: () => void;
  onUpdate: () => void;
  onRetry: () => void;
};

function Square({
  label,
  tip,
  children,
  ...button
}: {
  label: string;
  tip: ReactNode;
  children: ReactNode;
} & Omit<ComponentProps<typeof Button>, "aria-label" | "children">) {
  return (
    <TooltipRoot>
      <TooltipTrigger>
        <Button size="icon" aria-label={label} {...button} className="composer-primary">
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent>{tip}</TooltipContent>
    </TooltipRoot>
  );
}

/** The square button, and Stop beside it while a message would follow up on a running turn. */
export function PrimaryAction({ action, working, hint, shortcut, onSend, onStop, onResume, onUpdate, onRetry }: Props) {
  const t = useTranslation();
  const { canSubmit, blockedReason, disabled } = usePromptInput("PrimaryAction");
  const { kind, label } = action;
  // The project is still being cloned, or no agent answers: the buttons the composer had for these.
  if (kind === "unavailable")
    return (
      <Button type="button" size="icon" className="composer-retry" aria-label={label} title={label} disabled>
        <ToolbarGlyph name="arrow-up" />
      </Button>
    );
  if (kind === "retry")
    return (
      <Button type="button" size="icon" aria-label={label} className="composer-retry" title={label} onClick={onRetry}>
        <ToolbarGlyph name="arrow-up" />
      </Button>
    );
  const stop = working && kind !== "stop" && (
    <Square label={t("Stop")} tip={<>{t("Stop")}</>} variant="secondary" data-composer-stop="" onClick={onStop}>
      <Icon name="square" className="size-3.5" />
    </Square>
  );
  // A command goes through the form, where the session's own handling of it listens.
  if (kind === "run")
    return (
      <>
        {stop}
        <Button
          type="submit"
          size="icon"
          className="composer-retry"
          aria-label={label}
          title={label}
          disabled={disabled}
        >
          <ToolbarGlyph name="arrow-up" />
        </Button>
      </>
    );
  const icon = <Icon name={ICONS[kind] ?? "arrow-up"} className={kind === "stop" ? "size-3.5" : "size-4"} />;
  const keys = shortcut ? <KbdGroup keys={shortcut} /> : null;
  if (kind === "stop" || kind === "resume" || kind === "update") {
    const run = kind === "stop" ? onStop : kind === "resume" ? onResume : onUpdate;
    return (
      <>
        {stop}
        <Square
          label={label}
          tip={
            <>
              {hint ?? label} {kind === "stop" ? <KbdGroup keys="escape" /> : kind === "update" ? keys : null}
            </>
          }
          data-slot="prompt-input-submit"
          data-mode={kind}
          onClick={(event: MouseEvent<HTMLButtonElement>) => {
            // Updating a queue entry can turn this same node into a submit button
            // before the browser runs the click default. Keep the restored draft unsent.
            event.preventDefault();
            run();
          }}
        >
          {icon}
        </Square>
      </>
    );
  }
  const blocked = !canSubmit;
  return (
    <>
      {stop}
      <Square
        label={label}
        tip={
          blockedReason ?? (
            <>
              {hint ?? label} {keys}
            </>
          )
        }
        // Through the form, as before: a recording ends and adds its words before the message goes.
        type="submit"
        variant={blocked ? "secondary" : "default"}
        aria-disabled={blocked ? true : undefined}
        data-slot="prompt-input-submit"
        data-mode={kind}
        onClick={(event: MouseEvent<HTMLButtonElement>) => onSend(working && (event.metaKey || event.ctrlKey))}
      >
        {icon}
      </Square>
    </>
  );
}

/**
 * The served session's two ways into a running turn, each by name. They are apart from the square button so that
 * neither depends on a setting: Queue always queues on the server, Steer always steers.
 */
export function MidTurn({ id, report }: { id: string; report: (error: unknown) => void }) {
  const t = useTranslation();
  const { text, files, setText } = usePromptInput("MidTurn");
  const [waiting, setWaiting] = useState(false);
  const current = useRef(text);
  current.current = text;
  if (!text.trim() || files.length || isCommand(text) || text.trimStart().startsWith("!")) return null;
  const deliver = async (action: "steer" | "queue") => {
    setWaiting(true);
    try {
      await sessionAction(id, action, expandPastes(text, pastesOf(id)));
      if (current.current === text) setText("");
    } catch (error) {
      report(error);
    } finally {
      setWaiting(false);
    }
  };
  return (
    <>
      <PlainButton size="sm" type="button" variant="ghost" disabled={waiting} onClick={() => void deliver("queue")}>
        {t("Queue")}
      </PlainButton>
      <PlainButton size="sm" type="button" variant="secondary" disabled={waiting} onClick={() => void deliver("steer")}>
        {t("Steer")}
      </PlainButton>
    </>
  );
}
