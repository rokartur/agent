// The parts of the paired device's terminal screen that only show (MOB-05): the notice in place of a terminal this
// device may not have, the bar of keys a touch keyboard lacks, the options sheet, the sheet that attaches output, the
// question before a terminal closes, and the line under a terminal that lost its connection or its shell. The
// wording follows T3 Code nightly 6517 (apps/mobile/src/features/terminal) where it has the same thing to say.
import { Button } from "@rokartur/ui/button";
import type { PointerEvent } from "react";
import { Icon } from "./icon";
import { TERMINAL_PERMISSION, type Problem, type TerminalLimits, type TerminalSummary } from "./mobile-terminal-host";
import { BAR_KEYS, type BarKey, type Modifiers } from "./mobile-terminal-input";
import { ATTACH_MOST, FONT, attachment, fontStep, subtitleOf } from "./mobile-terminal-text";
import { OPERATE, SCOPE_TITLES, TERMINAL, offers, type Me } from "./mobile-transport";

/**
 * Why this device does not ask the computer for a terminal of a session, or null when it may ask. Decided from what
 * the pairing and the computer said about themselves, so a device without the permission makes no request at all.
 */
export function standingOf(known: Me | null, secret: boolean): Problem | null {
  const host = known?.host.name ?? "the computer";
  if (!known) {
    return {
      title: "Terminal access unavailable",
      detail: "This device is not paired with a computer.",
      action: "pair",
    };
  }
  if (secret) {
    return {
      title: "No terminal for a private session",
      detail: `A private session keeps nothing outside the computer, so a paired device gets no terminal in it. Open the terminal in Agent on ${host}.`,
      action: "none",
    };
  }
  if (!known.client.scopes.includes(TERMINAL)) {
    return {
      title: "Terminal access unavailable",
      detail: `This device was paired without the permission "${TERMINAL_PERMISSION}". Pair it again from Agent on ${host} and allow terminals there: its owner confirms them at the computer.`,
      action: "pair",
    };
  }
  if (!offers(known, "terminal_open")) {
    return {
      title: "Terminal access unavailable",
      detail: `${host} does not offer terminals to a paired device. Its Agent may be older than this page, or terminals for paired devices are turned off there. Open the terminal in Agent on the computer.`,
      action: "none",
    };
  }
  return null;
}

/** What stands in place of the terminal, with the one thing to do about it. */
export function Notice({
  problem,
  busy = false,
  onPair,
  onRetry,
}: {
  problem: Problem;
  busy?: boolean;
  onPair: () => void;
  onRetry: () => void;
}) {
  return (
    <div className="mt-notice" role="alert">
      <h2 className="mt-notice-title">{problem.title}</h2>
      <p className="m-hint">{problem.detail}</p>
      {problem.action === "pair" && (
        <Button variant="primary" onClick={onPair}>
          Pair again
        </Button>
      )}
      {problem.action === "retry" && (
        <Button variant="primary" disabled={busy} onClick={onRetry}>
          {busy ? "Trying…" : "Try again"}
        </Button>
      )}
    </div>
  );
}

/** Keeps the on-screen keyboard open: the terminal keeps the focus while a key of the bar is pressed. */
const keepFocus = (event: PointerEvent) => event.preventDefault();

/**
 * The keys a touch keyboard lacks. `typing` is whether anything can be typed: a terminal is shown and its shell runs.
 * `keyboard` is whether the terminal has the focus, which on a touch screen is whether its keyboard shows.
 */
export function KeyBar({
  modifiers,
  keyboard,
  typing,
  onKey,
}: {
  modifiers: Modifiers;
  keyboard: boolean;
  typing: boolean;
  onKey: (key: BarKey) => void;
}) {
  return (
    <div className="m-accessory" role="toolbar" aria-label="Terminal keys">
      {BAR_KEYS.map((key) => {
        const isKeyboard = key.kind === "action" && key.id === "keyboard";
        return (
          <button
            key={key.id}
            type="button"
            className="m-key"
            data-kind={key.kind}
            aria-label={isKeyboard ? (keyboard ? "Dismiss keyboard" : "Show keyboard") : key.name}
            aria-pressed={key.kind === "modifier" ? modifiers[key.id] : undefined}
            disabled={!typing && !isKeyboard}
            onPointerDown={keepFocus}
            onClick={() => onKey(key)}
          >
            {key.label}
          </button>
        );
      })}
    </div>
  );
}

/** The options of the shown terminal: text size, this device's terminals of the session, and what to do with one. */
export function OptionsBody({
  terminals,
  limits,
  current,
  fontSize,
  folder,
  busy,
  canAttach,
  onFont,
  onPick,
  onOpen,
  onAttach,
  onClose,
}: {
  terminals: TerminalSummary[];
  limits: TerminalLimits | null;
  current: string | null;
  fontSize: number;
  /** The name of the session's folder, where a new shell starts. */
  folder: string;
  /** The computer is being asked to open or close a terminal. */
  busy: boolean;
  /** Whether this pairing may change the session's message. */
  canAttach: boolean;
  onFont: (size: number) => void;
  onPick: (terminal: string) => void;
  onOpen: () => void;
  onAttach: () => void;
  onClose: () => void;
}) {
  const smaller = fontStep(fontSize, -1);
  const larger = fontStep(fontSize, 1);
  const running = terminals.filter((each) => each.status === "running").length;
  const full = limits !== null && running >= limits.terminals;
  return (
    <div className="mt-options">
      <div className="mt-size" role="group" aria-label="Text size">
        <span className="mt-size-label">Text size</span>
        <span className="mt-size-value" aria-live="polite">
          {fontSize}
        </span>
        <Button
          variant="secondary"
          size="sm"
          aria-label={`Smaller text, ${smaller}`}
          disabled={fontSize <= FONT.least}
          onClick={() => onFont(smaller)}
        >
          A−
        </Button>
        <Button
          variant="secondary"
          size="sm"
          aria-label={`Larger text, ${larger}`}
          disabled={fontSize >= FONT.most}
          onClick={() => onFont(larger)}
        >
          A+
        </Button>
      </div>
      <ul className="mt-terminals" aria-label="Terminals of this session">
        {terminals.map((each) => (
          <li key={each.terminal}>
            <button
              type="button"
              className="m-sheet-action mt-terminal-row"
              aria-current={each.terminal === current ? "true" : undefined}
              disabled={busy}
              onClick={() => onPick(each.terminal)}
            >
              <Icon name="square-terminal" />
              <span className="mt-row-text">
                <span className="mt-row-title">{each.label}</span>{" "}
                <span className="mt-row-note">{subtitleOf(each)}</span>
              </span>
              {each.terminal === current && <Icon name="check" />}
            </button>
          </li>
        ))}
      </ul>
      <div className="mt-row">
        <button
          type="button"
          className="m-sheet-action"
          aria-describedby="mt-open-note"
          disabled={busy || full}
          onClick={onOpen}
        >
          <Icon name="plus" />
          Open new terminal
        </button>
        <p id="mt-open-note" className="m-hint mt-row-hint">
          {full
            ? `This device has ${running} terminals running, the most it may have. Close one to open another.`
            : `Start another shell in ${folder || "this session's folder"}`}
        </p>
      </div>
      <div className="mt-row">
        <button
          type="button"
          className="m-sheet-action"
          aria-describedby={canAttach ? undefined : "mt-attach-note"}
          disabled={current === null || !canAttach}
          onClick={onAttach}
        >
          <Icon name="paperclip" />
          Attach output
        </button>
        {!canAttach && (
          <p id="mt-attach-note" className="m-hint mt-row-hint">
            Attaching output needs the permission "{SCOPE_TITLES[OPERATE]}".
          </p>
        )}
      </div>
      <button type="button" className="m-sheet-action mt-danger" disabled={current === null || busy} onClick={onClose}>
        <Icon name="close" />
        Close terminal
      </button>
    </div>
  );
}

/** The lines of the screen, to choose a range of them for the session's message, as T3 Code's sheet does. */
export function AttachBody({
  lines,
  range,
  busy,
  error,
  onLine,
  onAttach,
}: {
  lines: string[];
  range: { from: number; to: number };
  busy: boolean;
  error: string;
  onLine: (index: number) => void;
  onAttach: () => void;
}) {
  const first = Math.min(range.from, range.to);
  const last = Math.max(range.from, range.to);
  const chosen = attachment("", lines, first, last);
  const tooLarge = lines.slice(first, last + 1).join("\n").length > ATTACH_MOST;
  return (
    <div className="mt-attach">
      {lines.length === 0 ? (
        <p className="m-hint">There is no visible output to attach.</p>
      ) : (
        <>
          <p className="m-hint">Tap the first and last line to select a range.</p>
          <ol className="mt-lines" aria-label="Visible terminal output">
            {lines.map((line, index) => (
              // The lines of one captured screen: their place is their identity.
              // oxlint-disable-next-line react/no-array-index-key
              <li key={index}>
                <button
                  type="button"
                  className="mt-line"
                  aria-label={`Line ${index + 1}: ${line || "empty"}`}
                  aria-pressed={index >= first && index <= last}
                  onClick={() => onLine(index)}
                >
                  <span className="mt-line-number" aria-hidden="true">
                    {index + 1}
                  </span>
                  <span className="mt-line-text" aria-hidden="true">
                    {line || " "}
                  </span>
                </button>
              </li>
            ))}
          </ol>
        </>
      )}
      {tooLarge && <p className="m-hint">Select fewer lines to fit the context limit.</p>}
      {error && (
        <p role="alert" className="m-error">
          {error}
        </p>
      )}
      <div className="m-form-actions">
        <Button variant="primary" disabled={busy || chosen === "" || tooLarge} onClick={onAttach}>
          {busy ? "Attaching…" : "Attach selected output"}
        </Button>
      </div>
    </div>
  );
}

/** The question before a terminal closes, in T3 Code's words. */
export function CloseBody({
  label,
  busy,
  error,
  onConfirm,
  onCancel,
}: {
  label: string;
  busy: boolean;
  error: string;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  return (
    <div className="mt-close" data-terminal={label}>
      <p className="m-hint">This stops the running process and clears its history.</p>
      {error && (
        <p role="alert" className="m-error">
          {error}
        </p>
      )}
      <div className="m-form-actions">
        <Button variant="ghost" disabled={busy} onClick={onCancel}>
          Cancel
        </Button>
        <Button variant="danger-solid" disabled={busy} onClick={onConfirm}>
          {busy ? "Closing…" : "Close terminal"}
        </Button>
      </div>
    </div>
  );
}

/** What the line under the terminal has to say. */
export type BannerState =
  | { kind: "waiting"; problem: string }
  | { kind: "ended"; how: string }
  | { kind: "gone"; message: string };

/**
 * The line under a terminal whose connection is lost, whose shell ended, or which the computer took away. What the
 * terminal showed stays above it to read.
 */
export function Banner({
  state,
  busy,
  onRetry,
  onOpen,
  onClose,
}: {
  state: BannerState;
  busy: boolean;
  onRetry: () => void;
  onOpen: () => void;
  onClose: () => void;
}) {
  return (
    <div className="mt-banner" role={state.kind === "gone" ? "alert" : "status"} data-kind={state.kind}>
      <p className="mt-banner-text">
        {state.kind === "waiting" ? state.problem : state.kind === "ended" ? state.how : state.message}
      </p>
      <div className="mt-banner-actions">
        {state.kind === "waiting" && (
          <Button size="sm" variant="secondary" disabled={busy} onClick={onRetry}>
            Try now
          </Button>
        )}
        {state.kind === "ended" && (
          <Button size="sm" variant="ghost" disabled={busy} onClick={onClose}>
            Close
          </Button>
        )}
        {state.kind !== "waiting" && (
          <Button size="sm" variant="primary" disabled={busy} onClick={onOpen}>
            Open new terminal
          </Button>
        )}
      </div>
    </div>
  );
}
