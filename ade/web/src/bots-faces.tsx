// The faces of the bots' panel: a tile for each bot, the card beside it, what unfolds under it, and what a session is
// carried on to a bot as. The bigger list and its keys are `bots-panel.tsx`'s.
import { useHoverCard } from "@rokartur/ui/hover-card";
import { HoverCardContent, HoverCardRoot, HoverCardTrigger } from "./hover-card";
import { useEffect, useRef, type ComponentProps, type CSSProperties, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Figure } from "./bots-figure";
import { FIGURE_COLORS, figureOf } from "./bots-figures";
import type { Bot, BotSession } from "./bots-ipc";
import {
  age,
  lastActive,
  lineOf,
  STATUS_LABEL,
  statusOf,
  talksOf,
  talkStatus,
  type Belongings,
  type BotStatus,
} from "./bots-model";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { attend, nudge } from "./bots-motion";
import { ease, ms, pauseOffscreen, play, still } from "./motion";

/** The bot's color, for what glows, lights up or is ringed in it. */
export const tint = (bot: Bot) => ({ "--bot": FIGURE_COLORS[figureOf(bot.avatar).color] }) as CSSProperties;

/** What a bot or a conversation is at, as a dot; work is a bubble with three dots that type. */
export function Mark({ status, silent }: { status: BotStatus; silent?: boolean }) {
  const t = useTranslation();
  if (status === "idle" || status === "paused") return null;
  return (
    <span
      {...(silent ? { "aria-hidden": true } : { role: "img", "aria-label": t(STATUS_LABEL[status]) })}
      ref={status === "working" ? pauseOffscreen : undefined}
      className="bots-mark"
      data-status={status}
    >
      {status === "working" && [0, 1, 2].map((dot) => <i key={dot} />)}
    </span>
  );
}

/** A bot's figure, which moves by its status and by what stands under it, with a mark for the status. */
export function Marked({
  bot,
  size,
  status,
  line,
  offered,
}: {
  bot: Bot;
  size: number;
  status: BotStatus;
  line: string;
  offered: boolean;
}) {
  const marked = useRef<HTMLSpanElement>(null);
  const before = useRef({ status, line });
  useEffect(() => {
    const was = before.current;
    before.current = { status, line };
    if (was.status !== status) {
      const mark = marked.current!.querySelector(".bots-mark");
      if (mark)
        play(
          mark,
          [
            { scale: 0.4, opacity: 0 },
            { scale: 1, opacity: 1 },
          ],
          { duration: ms.spring, ease: ease.pop },
        );
    } else if (was.line !== line) nudge(marked.current!);
  }, [status, line]);
  return (
    <span ref={marked} className="bots-marked" style={{ width: size, height: size }}>
      <Figure avatar={bot.avatar} size={size} status={status} asleep={bot.state === "paused"} offered={offered} />
      <Mark status={status} />
    </span>
  );
}

const FACE = 38;
/** How many conversations a bot's card names. */
const NAMED = 3;

/** A bot as a face with its name. The count in its corner unfolds its conversations and a field for an order. */
export function Face({
  bot,
  of,
  now,
  unfolded,
  reachable,
  onUnfold,
  openSession,
  ...tile
}: {
  bot: Bot;
  of: Belongings | undefined;
  now: number;
  unfolded: boolean;
  /** The keys are on this face, so Tab goes on to its count. */
  reachable: boolean;
  onUnfold: () => void;
  openSession: (id: string) => void;
} & ComponentProps<"button"> & { "data-drop"?: boolean }) {
  const t = useTranslation();
  const status = statusOf(bot, of);
  const line = lineOf(bot, of, status, t).text;
  const talks = talksOf(of).length;
  return (
    <WithCard bot={bot} of={of} now={now} openSession={openSession}>
      <div className="bots-face" style={tint(bot)} data-status={status} data-unfolded={unfolded || undefined}>
        <button
          type="button"
          className="bots-face-tile press"
          aria-label={[
            bot.name,
            bot.captain ? t("captain") : "",
            status === "idle" ? "" : t(STATUS_LABEL[status]),
            line,
          ]
            .filter(Boolean)
            .join(", ")}
          {...tile}
        >
          <Marked bot={bot} size={FACE} status={status} line={line} offered={!!tile["data-drop"]} />
          <span className="bots-face-name" data-new={status === "unread" || undefined}>
            {bot.name}
          </span>
        </button>
        <button
          type="button"
          className="bots-face-count"
          data-over-bot={bot.id}
          data-none={!talks || undefined}
          tabIndex={reachable ? 0 : -1}
          aria-expanded={unfolded}
          aria-label={t("Conversations of {name}: {count}", { name: bot.name, count: talks })}
          onClick={onUnfold}
        >
          {talks > 99 ? "99+" : talks || ""}
          <Icon name="chevron-right" className="bots-chevron size-3" />
        </button>
      </div>
    </WithCard>
  );
}

/** Shows a bot's card beside `children`, one element, while the pointer rests on it or the keyboard is on the bot. */
export function WithCard({
  bot,
  of,
  now,
  openSession,
  children,
}: {
  bot: Bot;
  of: Belongings | undefined;
  now: number;
  openSession: (id: string) => void;
  children: ReactNode;
}) {
  return (
    <HoverCardRoot openDelay={350}>
      <HoverCardTrigger>
        <div className="bots-hover">
          <Held>{children}</Held>
        </div>
      </HoverCardTrigger>
      <HoverCardContent side="right" align="start" className="rounded-[0.99rem]! border-border bg-surface-raised">
        <Card bot={bot} of={of} now={now} openSession={openSession} />
      </HoverCardContent>
    </HoverCardRoot>
  );
}

/** The trigger is a plain element around the bot, so it never has the focus itself. Its own blur closes the card. */
function Held({ children }: { children: ReactNode }) {
  const { state, actions } = useHoverCard();
  return (
    <div
      className="contents"
      // A click opens the bot's page; it would open the card too, which then stays without a pointer to leave it.
      onClick={(event) => event.stopPropagation()}
      onFocus={(event) => {
        if (!event.target.matches(":focus-visible:not([data-over-bot])")) return;
        state.inside.current.focus = true;
        actions.show();
      }}
    >
      {children}
    </div>
  );
}

function Card({
  bot,
  of,
  now,
  openSession,
}: {
  bot: Bot;
  of: Belongings | undefined;
  now: number;
  openSession: (id: string) => void;
}) {
  const t = useTranslation();
  const status = statusOf(bot, of);
  // What it works on is among the conversations below, so while it works the card has its last words.
  const line = lineOf(bot, of, status === "working" ? "idle" : status, t);
  const talks = talksOf(of);
  return (
    <div className="bots-peek">
      <header>
        <Figure avatar={bot.avatar} size={40} status={status} asleep={bot.state === "paused"} />
        <span className="bots-peek-who">
          <strong>{bot.name}</strong>
          <span>{bot.role || (bot.captain ? t("Captain") : t("Bot"))}</span>
        </span>
        <span className="bots-time">{age(lastActive(of), now, t)}</span>
      </header>
      {line.text !== bot.role && (
        <p className="bots-peek-line" data-tone={line.tone || undefined}>
          <Icon name="message-circle" className="size-3.5" />
          <span>{line.text}</span>
        </p>
      )}
      {talks.length > 0 && (
        <div className="bots-peek-talks">
          {talks.slice(0, NAMED).map((session) => (
            <button key={session.id} type="button" onClick={() => openSession(session.id)}>
              <span>{session.title}</span>
              <Mark status={talkStatus(session)} />
            </button>
          ))}
          {talks.length > NAMED && (
            <p>
              {talks.length - NAMED} {t("more")}
            </p>
          )}
        </div>
      )}
    </div>
  );
}

/** A conversation under its bot's face. */
export function Talk({
  bot,
  session,
  now,
  ...row
}: { bot: Bot; session: BotSession; now: number } & ComponentProps<"button">) {
  const t = useTranslation();
  return (
    <button type="button" className="bots-talk" style={tint(bot)} {...row}>
      <span className="bots-chat-name">{session.title}</span>
      <Mark status={talkStatus(session)} />
      <span className="bots-time">{age(session.updated, now, t)}</span>
    </button>
  );
}

/** One line that gives the bot a job without leaving what is open. */
export function Order({
  bot,
  text,
  locked,
  sending,
  onText,
  onSend,
  ...field
}: {
  bot: Bot;
  text: string;
  /** Bots are read-only, or this one is paused. */
  locked: boolean;
  sending: boolean;
  onText: (text: string) => void;
  onSend: () => void;
} & Omit<ComponentProps<"input">, "onChange">) {
  const t = useTranslation();
  return (
    <form
      className="bots-order"
      style={tint(bot)}
      onSubmit={(event) => {
        event.preventDefault();
        if (text.trim() && !locked && !sending) onSend();
      }}
    >
      <input
        aria-label={t("Give {name} a job", { name: bot.name })}
        placeholder={locked ? t("Takes no work now") : t("Give {name} a job…", { name: bot.name })}
        value={text}
        // Not `disabled`: the arrow keys stop here, and the field says why it takes nothing.
        readOnly={locked || sending}
        onChange={(event) => {
          onText(event.target.value);
          attend(faceOf(bot, event.target), event.target);
        }}
        {...field}
      />
      <button type="submit" aria-label={t("Start the job")} disabled={!text.trim() || locked || sending}>
        <Icon name="arrow-up" className="size-3.5" />
      </button>
    </form>
  );
}

/** The bot in the list `from` is in. */
export const faceOf = (bot: Bot, from: Element) =>
  from.closest(".session-list")?.querySelector(`[data-bot="${CSS.escape(bot.id)}"]`);

// A drag's own picture cannot change on the way, so it is one clear pixel and `Carried` follows the pointer instead.
const CLEAR = typeof Image === "undefined" ? null : new Image();
if (CLEAR) CLEAR.src = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
export function clearPicture(data: DataTransfer) {
  if (CLEAR?.complete && CLEAR.naturalWidth) data.setDragImage(CLEAR, 0, 0);
}

/** The session on its way, and the bot that would take it. */
export function Carried({ title, to }: { title: string; to: Bot | undefined }) {
  const t = useTranslation();
  const chip = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const follow = (event: DragEvent) => {
      const at = chip.current;
      if (!at) return;
      at.style.visibility = "visible";
      at.style.transform = `translate(${event.clientX + 12}px, ${event.clientY + 12}px) rotate(-1.5deg)`;
    };
    document.addEventListener("dragover", follow, true);
    return () => document.removeEventListener("dragover", follow, true);
  }, []);
  return createPortal(
    <div ref={chip} aria-hidden className="bots-carried" data-to={!!to || undefined} style={to && tint(to)}>
      <strong>{title}</strong>
      {to && (
        <span>
          <Figure avatar={to.avatar} size={14} /> {t("Give to {name}", { name: to.name })}
        </span>
      )}
    </div>,
    document.body,
  );
}

/** The session that is let go over a bot goes into its face; settles once it is in. Called before `Carried` leaves. */
export async function swallowed(face: Element) {
  const chip = document.querySelector<HTMLElement>(".bots-carried");
  if (!chip || still()) return;
  const flying = chip.cloneNode(true) as HTMLElement;
  // The look it ends with, for the frame between the end of the flight and its removal.
  flying.style.opacity = "0";
  document.body.append(flying);
  const to = (face.querySelector("[data-does]") ?? face).getBoundingClientRect();
  const x = to.x + to.width / 2 - chip.offsetWidth / 2;
  const y = to.y + to.height / 2 - chip.offsetHeight / 2;
  const flight = play(
    flying,
    [
      { transform: `${chip.style.transform} scale(1)`, opacity: 1 },
      { opacity: 0.9, offset: 0.7 },
      { transform: `translate(${x}px, ${y}px) rotate(0deg) scale(0.2)`, opacity: 0 },
    ],
    { duration: ms.spring, ease: ease.exit },
  );
  await flight!.finished;
  flying.remove();
}
