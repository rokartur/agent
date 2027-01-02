import { panelCancel } from "./panel-keys";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Kbd } from "@rokartur/ui/kbd";
import { Markdown } from "@rokartur/ui/markdown";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { ScrollArea } from "@rokartur/ui/scroll-area";
import { Textarea } from "@rokartur/ui/textarea";
import { cn } from "cn";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentProps,
  type KeyboardEvent as ReactKeyboardEvent,
  type RefObject,
} from "react";
import { flushSync } from "react-dom";
import { BannerButton } from "./composer-banner";
import { DateField } from "./date-field";
import { useFieldHeight } from "./field-height";
import { Icon, ToolbarGlyph } from "./icon";
import { msg, useTranslation } from "./internationalization";
import { ease, ms, play } from "./motion";
import { OPTION_ROW, optionTone } from "./option-row";
import "./question-form.css";
import { questionDrafts, type Address } from "./question-drafts";
import { answerFilePolicy, clipboardFiles, type AnswerFilePolicy } from "./question-files";
import { AnswerFileButton, AnswerFiles, answerDropTarget, useQuestionUploads } from "./question-uploads";
import {
  answerFailure,
  ask,
  CANCEL,
  DECLINE,
  emptyDraft,
  missing,
  pick,
  problem,
  reply,
  restore,
  write,
  type Asked,
  type Draft,
  type Question,
  type Reply,
} from "./question";

type Props = {
  /** Scope pending answers to their agent session and exact JSON-RPC request. */
  owner?: string;
  requestKey?: string;
  /** The agent's message, markdown. */
  message: string;
  /** `requestedSchema` of the agent's `elicitation/create`, as it came. */
  schema: unknown;
  /** Sends ACP's result for the question. A rejection keeps the form open, so the answer can be sent again. */
  onReply: (value: unknown) => Promise<unknown>;
  /** Enter sends typed text, as in the composer; otherwise Enter breaks the line and mod+Enter sends. */
  enterSends?: boolean;
  onStop?: () => void;
  /** While this answer owns the composer, move its controls here and target only this text field. */
  controlsSlot?: (host: HTMLElement | null, field: HTMLTextAreaElement | HTMLInputElement | null) => void;
};

/** The agent's question over the composer, as T3 Code's ComposerPendingUserInputPanel asks it: one question at a
 * time with its options, a field for an answer of the user's own, and the buttons that move on and send. Nothing is
 * picked, focused or sent before the user does it. */
export function QuestionForm({
  owner,
  requestKey,
  message,
  schema,
  onReply,
  enterSends = true,
  onStop,
  controlsSlot,
}: Props) {
  const signature = JSON.stringify(schema) ?? "";
  // oxlint-disable-next-line react-hooks/exhaustive-deps -- a refetch hands over an equal schema as a new object
  const asked = useMemo(() => ask(message, schema), [message, signature]);
  const address = useMemo(
    () => (owner && requestKey ? { owner, requestKey, signature: JSON.stringify([message, signature]) } : undefined),
    [owner, requestKey, message, signature],
  );
  return (
    <Form
      key={JSON.stringify([owner, requestKey, message, signature])}
      address={address}
      filePolicy={answerFilePolicy(schema)}
      asked={asked}
      onReply={onReply}
      enterSends={enterSends}
      onStop={onStop}
      controlsSlot={controlsSlot}
    />
  );
}

/** How long a single choice shows as picked before the form moves on, as in T3 Code. */
const ADVANCE_MS = 200;
/** A secret question's draft holds this in place of what was typed, which stays in a ref. */
const TYPED = "•";

const mac = () => /mac/i.test(navigator.platform);

/** `text-danger` is 4.3:1 on the answer card's tint in the light theme; a little of the foreground clears 4.5:1 in
 * both themes. */
const DANGER = "text-[color-mix(in_srgb,var(--danger)_85%,var(--foreground))]";
/** Around a library field: its message rows line up with the typed text and its error takes `DANGER`. */
const FIELD = "pb-1 [&>div>span]:px-3 [&_[role=alert]]:text-[color-mix(in_srgb,var(--danger)_85%,var(--foreground))]";

const EDITABLE = 'input, textarea, select, .date-input, [contenteditable]:not([contenteditable="false"])';
const POPUPS =
  '[role="dialog"], [aria-modal="true"], [role="menu"], [role="listbox"], [role="combobox"], [data-slot$="popup"]';

function Form({
  address,
  filePolicy,
  asked,
  onReply,
  enterSends,
  onStop,
  controlsSlot,
}: {
  address?: Address;
  filePolicy: AnswerFilePolicy | null;
  asked: Asked;
  onReply: Props["onReply"];
  enterSends: boolean;
  onStop?: () => void;
  controlsSlot?: Props["controlsSlot"];
}) {
  const t = useTranslation();
  const { questions, context, unsupported } = asked;
  const [initial] = useState(() => address && questionDrafts.read(address));
  const [index, setIndex] = useState(initial?.index ?? 0);
  const [drafts, setDrafts] = useState<Record<string, Draft>>(initial?.drafts ?? {});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [collapsed, setCollapsed] = useState(initial?.collapsed ?? false);
  const [following, setFollowing] = useState(false);
  const [status, setStatus] = useState<"open" | "sending" | "sent">("open");
  const [failure, setFailure] = useState("");
  const secrets = useRef(new Map<string, string>());
  const root = useRef<HTMLElement>(null);
  const options = useRef<HTMLDivElement>(null);
  /** A date's field is the group of its segments. */
  const field = useRef<HTMLInputElement | HTMLTextAreaElement | HTMLDivElement>(null);
  const controls = useRef<HTMLDivElement>(null);
  const heading = useRef<HTMLDivElement>(null);
  const viewport = useRef<HTMLDivElement>(null);
  const timer = useRef<number | null>(null);
  const sending = useRef(false);
  const edited = useRef(false);
  /** Where the focus goes once the next question shows: it stays with the options or the field it was in. */
  const focusNext = useRef<"options" | "field" | null>(null);
  const textId = useId();
  const errorId = useId();
  const panelId = useId();

  const question = questions[index] as Question | undefined;
  const busy = status !== "open";
  const draftOf = (asked: Question) => drafts[asked.id] ?? emptyDraft(asked);
  /** A question's draft with what was really typed, for checks and for sending. */
  const full = (asked: Question, draft = draftOf(asked)): Draft =>
    asked.secret && draft.text ? { ...draft, text: secrets.current.get(asked.id) ?? "" } : draft;
  const draft = question ? draftOf(question) : null;
  const error = question ? (errors[question.id] ?? "") : "";
  const last = index >= questions.length - 1;
  const answerable = unsupported.length === 0;

  const latest = useRef({ index, drafts, onReply });
  latest.current = { index, drafts, onReply };

  const clearTimer = () => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
  };
  const uploads = useQuestionUploads({
    address,
    policy: filePolicy,
    initial: initial?.attachments,
    busy,
    edit: () => {
      clearTimer();
      edited.current = true;
    },
  });
  const { restore: restoreFiles, files } = uploads;
  const unfinished = files.find((item) => item.state !== "done" || !item.ticket);
  const incomplete = unfinished?.question === index;
  useLayoutEffect(() => {
    if (!address) return;
    return questionDrafts.subscribe(address, (saved) => {
      if (sending.current || edited.current || secrets.current.size) return;
      clearTimer();
      setIndex(saved.index);
      setDrafts(saved.drafts);
      restoreFiles(saved.attachments);
      setCollapsed(saved.collapsed);
      setErrors({});
    });
  }, [address, restoreFiles]);
  // Only edits publish a snapshot. A newly mounted popup cannot overwrite the main window's draft with an empty form.
  useLayoutEffect(() => {
    if (address && edited.current && !sending.current) {
      questionDrafts.save(address, questions, { index, drafts, collapsed, attachments: files });
    }
    edited.current = false;
  }, [address, questions, index, drafts, collapsed, files]);
  useEffect(
    () => () => {
      clearTimer();
      // What was typed into a secret field does not outlive the form.
      // oxlint-disable-next-line react-hooks/exhaustive-deps -- the map, not a node
      secrets.current.clear();
    },
    [],
  );

  const send = (value: Reply, failed: string) => {
    if (sending.current) return;
    sending.current = true;
    clearTimer();
    setStatus("sending");
    setFailure("");
    Promise.resolve()
      .then(() => (value.action === "accept" && files.length ? uploads.submit(value) : latest.current.onReply(value)))
      .then(
        () => {
          secrets.current.clear();
          if (address) questionDrafts.forget(address);
          setStatus("sent");
        },
        (reason: unknown) => {
          sending.current = false;
          setStatus("open");
          setFailure(answerFailure(failed, reason, secrets.current.size > 0, t));
        },
      );
  };

  const show = (to: number) => {
    clearTimer();
    setFollowing(false);
    const active = document.activeElement;
    focusNext.current = options.current?.contains(active)
      ? "options"
      : field.current?.contains(active)
        ? "field"
        : null;
    edited.current = true;
    setCollapsed(false);
    setIndex(to);
  };

  /** Moves to the next question; the last one, and `submit`, send the form. A problem stays on its question. */
  const advance = (submit = false) => {
    if (sending.current || incomplete) return;
    clearTimer();
    const { index, drafts } = latest.current;
    const at = (asked: Question) => full(asked, drafts[asked.id] ?? emptyDraft(asked));
    const stuck = (ix: number) => {
      const found = problem(questions[ix], at(questions[ix]), t);
      if (found === null) return false;
      setErrors((errors) => ({ ...errors, [questions[ix].id]: found }));
      edited.current = ix !== index || collapsed;
      if (ix !== index) setIndex(ix);
      setCollapsed(false);
      focusNext.current = "field";
      return true;
    };
    if (!submit && index < questions.length - 1) {
      if (!stuck(index)) show(index + 1);
      return;
    }
    if (unfinished) {
      show(unfinished.question);
      return;
    }
    if (questions.some((_, ix) => stuck(ix))) return;
    const drawn = Object.fromEntries(questions.map((asked) => [asked.id, at(asked)]));
    send(reply(questions, drawn), t("Your answer was not sent."));
  };

  const change = (asked: Question, next: Draft) => {
    edited.current = true;
    setDrafts((drafts) => ({ ...drafts, [asked.id]: next }));
    setErrors((errors) => Object.fromEntries(Object.entries(errors).filter(([id]) => id !== asked.id)));
    setFailure("");
  };

  const choose = (asked: Question, value: string) => {
    if (sending.current) return;
    const before = draftOf(asked);
    let next = pick(asked, before, value);
    if (next === before) return;
    // A pick replaces typed text. A secret is dropped; any other text can be taken back.
    const replaced = before.text.trim() !== "" && next.text === "";
    if (replaced && asked.secret) {
      secrets.current.delete(asked.id);
      if (field.current instanceof HTMLInputElement) field.current.value = "";
      next = { ...next, aside: "" };
    }
    change(asked, next);
    clearTimer();
    if (asked.kind === "multi" || (replaced && !asked.secret) || files.length) return;
    // The pick shows before the form moves on. The move reads the drafts of the render that follows this one.
    timer.current = window.setTimeout(() => {
      timer.current = null;
      flushSync(() => advance());
    }, ADVANCE_MS);
  };

  const type = (asked: Question, text: string) => {
    clearTimer();
    if (asked.secret) secrets.current.set(asked.id, text);
    change(asked, write(asked, draftOf(asked), asked.secret && text ? TYPED : text));
  };

  // The next question's field or options take the focus the last one's had; a field never hands it to an option,
  // where a second Enter would pick one.
  useLayoutEffect(() => {
    const from = focusNext.current;
    focusNext.current = null;
    if (from === null) return;
    const pressed = options.current?.querySelector<HTMLElement>('[aria-pressed="true"]');
    const first = options.current?.querySelector<HTMLElement>("button");
    const to = from === "options" ? (pressed ?? first ?? field.current) : field.current;
    (to ?? heading.current)?.focus();
  }, [index, error]);

  // The next question comes from the side it lies on. The keys and the focus are on it from the first frame.
  const cameFrom = useRef(index);
  useLayoutEffect(() => {
    const by = Math.sign(index - cameFrom.current);
    cameFrom.current = index;
    const body = heading.current?.parentElement;
    if (by && body)
      play(body, [{ opacity: 0, translate: `${8 * by}px 0` }, {}], { duration: ms.standard, ease: ease.enter });
  }, [index]);

  const shortcuts = answerable && !busy && !collapsed ? Math.min(question?.choices.length ?? 0, 9) : 0;
  /** The digit after the last option is the answer of the user's own, as in the CLI. */
  const digits = shortcuts > 0 && question?.typed ? Math.min(shortcuts + 1, 9) : shortcuts;
  const inAnswerBox = useSyncExternalStore(
    subscribeToFocus,
    () => isAnswerBox(root.current, document.activeElement),
    no,
  );
  const pressDigit = useRef<(digit: number) => void>(() => {});
  pressDigit.current = (digit) => {
    const choice = question?.choices[digit - 1];
    if (question && choice) choose(question, choice.value);
    else field.current?.focus();
  };
  useEffect(() => {
    if (digits === 0) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || event.keyCode === 229) return;
      const target = event.target instanceof Element ? event.target : null;
      let digit: number;
      if (target?.closest(EDITABLE)) {
        // A bare digit types there, so the answer boxes take a modifier and other fields are left alone.
        if (!isAnswerBox(root.current, target)) return;
        digit = modifiedDigit(event);
      } else {
        if (event.metaKey || event.ctrlKey || event.altKey) return;
        if (target?.closest(POPUPS) || !ownsKeys(root.current, target)) return;
        digit = Number.parseInt(event.key, 10);
      }
      if (Number.isNaN(digit) || digit < 1 || digit > digits) return;
      event.preventDefault();
      // A held key picks once.
      if (!event.repeat) pressDigit.current(digit);
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [digits]);
  // A question taller than its box is read with the page keys from anywhere in the form, and with nothing focused.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const down = event.key === "PageDown";
      if ((!down && event.key !== "PageUp") || event.defaultPrevented || event.isComposing) return;
      if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
      const [form, box, target] = [root.current, viewport.current, event.target as Element | null];
      if (!form || !box || box.scrollHeight <= box.clientHeight) return;
      if (target === document.body ? !ownsKeys(form, target) : !form.contains(target)) return;
      event.preventDefault();
      box.scrollBy({ top: (down ? 1 : -1) * box.clientHeight * 0.875 });
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, []);

  const onFieldKey = (event: ReactKeyboardEvent<HTMLElement>) => {
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    const line = event.currentTarget instanceof HTMLTextAreaElement;
    const breaks = event.key === "Enter" ? event.altKey : event.ctrlKey && event.key.toLowerCase() === "j";
    if (breaks && !event.metaKey && !event.shiftKey) {
      event.preventDefault();
      // Typed through the browser, so undo takes it back and the field reports it.
      if (line) document.execCommand("insertText", false, "\n");
      return;
    }
    if (event.key !== "Enter") return;
    const mod = event.metaKey || event.ctrlKey;
    if (event.shiftKey || event.altKey || (line && !enterSends && !mod)) return;
    event.preventDefault();
    if (!event.repeat && question && !missing(question, full(question))) advance();
  };

  /** Moves the focus by one option; past either end it goes to the answer of the user's own. */
  const step = (from: Element, by: 1 | -1) => {
    const all = [...(options.current?.querySelectorAll<HTMLElement>("button") ?? [])];
    (all[all.indexOf(from as HTMLElement) + by] ?? field.current)?.focus();
  };

  const onOptionKey = (event: ReactKeyboardEvent<HTMLButtonElement>) => {
    const press = event.key === "Enter" || event.key === " ";
    // A held Enter or Space would answer the next question with the option that lands under the focus.
    if (press && event.repeat) return event.preventDefault();
    if (press) {
      // Shows an option that was scrolled away first, so nobody picks one they do not see.
      const [box, row] = [viewport.current?.getBoundingClientRect(), event.currentTarget.getBoundingClientRect()];
      const line = row.top + Math.min(row.height, 32) / 2;
      if (box && (line < box.top || line > box.bottom)) {
        event.preventDefault();
        event.currentTarget.scrollIntoView({ block: "nearest" });
      }
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    step(event.currentTarget, event.key === "ArrowDown" ? 1 : -1);
  };

  const numbered = t("Question {number}", { number: index + 1 });
  const header = question ? question.header || numbered : answerable ? t("Confirm") : t("Question");
  const primary = busy
    ? status === "sent"
      ? msg("Sent")
      : msg("Submitting...")
    : !question
      ? msg("Accept")
      : !last
        ? msg("Next question")
        : index > 0
          ? msg("Submit answers")
          : msg("Submit answer");
  const blocked = question ? missing(question, full(question)) : false;
  const toggle = collapsed ? t("Show the question and its options") : t("Hide the question and its options");
  const fieldError = question?.typed ? error : "";
  const custom = !!question?.typed && answerable && !question.secret && !question.format && question.kind !== "number";
  useLayoutEffect(() => {
    if (following || !controlsSlot) return;
    // Voice input writes to a text answer only: never to a secret, a date or a number.
    controlsSlot(controls.current, custom ? (field.current as HTMLTextAreaElement | null) : null);
    return () => controlsSlot(null, null);
  }, [controlsSlot, following, custom, index]);
  const switchEditor = () => {
    clearTimer();
    setFollowing(!following);
    requestAnimationFrame(() => {
      if (following) field.current?.focus();
      else root.current?.parentElement?.querySelector<HTMLTextAreaElement>("textarea[name=message]")?.focus();
    });
  };

  const failed = failure && (
    <p role="alert" className={cn("px-2 pb-2 text-xs", DANGER)}>
      {failure}
    </p>
  );

  return (
    <section
      ref={root}
      onKeyDownCapture={(event) => {
        if (event.defaultPrevented || event.nativeEvent.isComposing || busy || following) return;
        // The picker of a date and the menu of answer options have their own keys, Escape too.
        if ((event.target as Element).closest('.date-input > [role="dialog"], [role="menu"]')) return;
        if (event.key === "Escape" || panelCancel(event.nativeEvent)) {
          event.preventDefault();
          event.stopPropagation();
          if (!event.repeat) send(CANCEL, t("The question was not dismissed."));
          return;
        }
        if (custom && event.ctrlKey && !event.altKey && !event.metaKey && event.key === "v" && mac()) {
          event.preventDefault();
          event.stopPropagation();
          if (event.repeat) return;
          const failed = () => setFailure(t("Could not paste the image. Check clipboard access and try again."));
          void clipboardFiles().then((files) => {
            if (!files.length) failed();
            else if (root.current) uploads.add(index, files);
          }, failed);
          return;
        }
        if (event.metaKey || event.altKey) return;
        const onField = field.current?.contains(event.target as Node) ?? false;
        const onOption = options.current?.contains(event.target as Node) ?? false;
        if (!onField && !onOption) return;
        const move = (to: number) => {
          event.preventDefault();
          event.stopPropagation();
          if (to >= 0 && to < questions.length) show(to);
        };
        // The CLI's Ctrl+N and Ctrl+P. Elsewhere than on macOS they are the window's own shortcuts.
        const letter = event.ctrlKey && mac() && !event.shiftKey ? event.key.toLowerCase() : "";
        if (event.ctrlKey && letter !== "n" && letter !== "p") return;
        if (onOption) {
          if (letter) {
            event.preventDefault();
            event.stopPropagation();
            step(event.target as Element, letter === "n" ? 1 : -1);
            return;
          }
          // Tab goes through the questions from their options; the field leaves it to the window, so the buttons stay
          // in reach. Past the first and the last question it leaves the form.
          if (event.key === "Tab" && (event.shiftKey ? index > 0 : index < questions.length - 1))
            return move(index + (event.shiftKey ? -1 : 1));
          // A character typed on an option starts the answer of the user's own: the focus moves before it lands.
          const digit = Number.parseInt(event.key, 10);
          if (event.key.length === 1 && event.key !== " " && !(digit >= 1 && digit <= digits)) {
            const box = field.current;
            box?.focus();
            if (box instanceof HTMLTextAreaElement) box.setSelectionRange(box.value.length, box.value.length);
            return;
          }
        }
        if (event.shiftKey) return;
        if (onField && field.current instanceof HTMLDivElement) {
          // With no question that way the arrow goes through the segments.
          const to = index + (event.key === "ArrowLeft" ? -1 : 1);
          const jumps = to >= 0 && to < questions.length && !draft?.text;
          if (jumps && (event.key === "ArrowLeft" || event.key === "ArrowRight")) move(to);
          return;
        }
        const box = onField ? (field.current as HTMLInputElement | HTMLTextAreaElement) : null;
        if ((event.key === "ArrowUp" || letter === "p") && box) {
          // Inside typed text the arrow moves by lines, and leaves the field once it has nowhere to go.
          const all = options.current?.querySelectorAll("button");
          if (!all?.length) return;
          const leave = () => all[all.length - 1].focus();
          if (box.value && box.selectionEnd !== 0) {
            const at = box.selectionEnd;
            requestAnimationFrame(() => {
              if (document.activeElement === box && box.selectionEnd === at) leave();
            });
            return;
          }
          event.preventDefault();
          event.stopPropagation();
          leave();
        } else if ((event.key === "ArrowLeft" || event.key === "ArrowRight") && !box?.value) {
          move(index + (event.key === "ArrowLeft" ? -1 : 1));
        }
      }}
      data-question-form=""
      data-question={question?.id}
      data-question-editor={following ? undefined : ""}
      data-custom-answer={custom ? "" : undefined}
      aria-label={t("Question from the agent")}
      {...(custom ? answerDropTarget(uploads, index) : {})}
      aria-busy={busy}
      className="question-form flex w-full shrink-0 flex-col text-foreground"
    >
      <div className="composer-banners">
        <div className="composer-banner">
          {questions.length > 1 && (
            <span className="sr-only" aria-live="polite">
              {t("Question {position} of {total}", { position: index + 1, total: questions.length })}
            </span>
          )}
          <div className="flex items-center pe-3">
            <button
              type="button"
              data-status-line=""
              aria-expanded={!collapsed}
              aria-controls={panelId}
              title={toggle}
              onClick={() => {
                edited.current = true;
                setCollapsed(!collapsed);
              }}
              className="flex min-h-8 min-w-0 flex-1 items-center gap-1 rounded-panel ps-[22px] pe-1 text-start"
            >
              <span dir="auto" className={cn("min-w-0 text-muted", collapsed ? "max-w-1/2 truncate" : "wrap-anywhere")}>
                {header}
              </span>
              {collapsed && question && (
                <>
                  <span aria-hidden="true" className="text-muted">
                    ·
                  </span>
                  <span dir="auto" className="min-w-0 flex-1 truncate text-secondary">
                    {question.text}
                  </span>
                </>
              )}
              {questions.length > 1 && (
                <span className="ms-auto flex-none font-medium text-muted tabular-nums">
                  {index + 1}/{questions.length}
                </span>
              )}
              <Icon
                name="chevron-down"
                className={cn(
                  "mx-1 size-3.5 text-muted transition-[rotate] duration-(--duration-standard) ease-spring",
                  questions.length < 2 && "ms-auto",
                  collapsed && "rotate-180",
                )}
              />
            </button>
            {following && (
              <BannerButton
                icon
                disabled={busy}
                aria-label={t("Return to the answer")}
                title={t("Return to the answer")}
                onClick={switchEditor}
              >
                <ToolbarGlyph name="arrow-left" className="size-3.5" />
              </BannerButton>
            )}
            <BannerButton
              icon
              disabled={busy}
              aria-label={t("Dismiss question without answering")}
              title={t("Dismiss question without answering")}
              onClick={() => send(CANCEL, t("The question was not dismissed."))}
            >
              <ToolbarGlyph name="x" className="size-3.5" />
            </BannerButton>
          </div>
          <div id={panelId} inert={collapsed} className="question-fold" data-open={collapsed ? undefined : ""}>
            <div>
              {/* A new question starts at the top, not at the last one's scroll offset. */}
              <ScrollArea
                key={question?.id ?? ""}
                viewportRef={viewport}
                label={t("Question and its options")}
                maxHeight="min(24rem, 40dvh)"
              >
                <div className="wrap-anywhere pt-0.5 ps-[22px] pe-4 pb-2">
                  {context && (
                    <div className="question-heading pt-0.5 text-foreground/85">
                      <Markdown text={context} smooth={false} />
                    </div>
                  )}
                  {question && (
                    <div
                      ref={heading}
                      id={textId}
                      tabIndex={-1}
                      dir="auto"
                      className="question-heading pt-0.5 text-foreground/85 outline-none"
                    >
                      <Markdown text={question.text} smooth={false} />
                    </div>
                  )}
                  {!answerable && (
                    <p role="alert" className="pt-1.5 text-sm text-foreground/85">
                      {t(
                        "This question has fields Agent cannot show: {fields}. Decline it, or answer it where the agent runs.",
                        { fields: unsupported.join(", ") },
                      )}
                    </p>
                  )}
                  {question && answerable && question.choices.length > 0 && (
                    <div
                      ref={options}
                      role="group"
                      aria-labelledby={textId}
                      aria-describedby={error && !question.typed ? errorId : undefined}
                      className="-ms-1.5 mt-1.5"
                    >
                      {question.choices.map((choice, ix) => {
                        const selected = draft!.picked.includes(choice.value);
                        return (
                          <button
                            key={choice.value}
                            type="button"
                            aria-pressed={selected}
                            aria-keyshortcuts={
                              ix < shortcuts ? (inAnswerBox ? `Alt+${ix + 1}` : String(ix + 1)) : undefined
                            }
                            disabled={busy}
                            onClick={() => choose(question, choice.value)}
                            onKeyDown={onOptionKey}
                            className={cn(OPTION_ROW, optionTone(selected, busy))}
                          >
                            {/* The 20px slots match the label's line box, so the mark and the key stay on its first line. */}
                            <span className="pointer-events-none flex h-5 flex-none items-center">
                              <Mark box={question.kind === "multi"} checked={selected} />
                            </span>
                            <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                              <span dir="auto" className="text-sm font-medium">
                                {question.kind === "boolean" ? t(choice.label) : choice.label}
                              </span>
                              {choice.description && (
                                <span className="text-[11px]/4 text-muted">{choice.description}</span>
                              )}
                              {choice.preview && (
                                <span
                                  dir="auto"
                                  className="max-h-32 overflow-auto rounded-sm bg-surface-muted p-2 font-mono text-xs whitespace-pre-wrap wrap-anywhere"
                                >
                                  {choice.preview}
                                </span>
                              )}
                            </span>
                            {/* Fits "Alt 9": if the slot grew with the focus, the options would wrap anew and move the button
                            being pressed. */}
                            {ix < 9 && (
                              <span aria-hidden className="flex h-5 min-w-10 flex-none items-center justify-end">
                                <Kbd
                                  className="question-shortcut"
                                  size="sm"
                                  keys={inAnswerBox && shortcuts > 0 ? `alt+${ix + 1}` : String(ix + 1)}
                                />
                              </span>
                            )}
                          </button>
                        );
                      })}
                    </div>
                  )}
                  {error && !question?.typed && (
                    <p id={errorId} role="alert" className={cn("pt-1 text-xs", DANGER)}>
                      {error}
                    </p>
                  )}
                </div>
              </ScrollArea>
            </div>
          </div>
          {following && failed}
        </div>
      </div>
      {!following && (
        <div className="question-composer">
          {custom && <AnswerFiles uploads={uploads} index={index} disabled={busy} />}
          {question?.typed && answerable ? (
            <Answer
              // A field of its own per question: a secret's is uncontrolled.
              key={question.id}
              ref={field}
              question={question}
              header={header}
              draft={draft!}
              secret={secrets.current.get(question.id) ?? ""}
              error={fieldError}
              describedBy={collapsed ? undefined : textId}
              disabled={busy}
              onType={(text) => type(question, text)}
              onKeyDown={onFieldKey}
            />
          ) : (
            <p className="question-idle">{question && answerable && t("Choose an option above")}</p>
          )}
          {question && draft!.aside && (
            <p className="px-2 pb-1 text-xs text-secondary">
              {t("Your typed text was set aside.")}{" "}
              <button
                type="button"
                disabled={busy}
                onClick={() => change(question, restore(draft!))}
                className="press rounded-sm font-medium text-foreground underline underline-offset-2"
              >
                {t("Use it instead")}
              </button>
            </p>
          )}
          {failed}
          <div className="question-actions">
            <div className="me-auto flex items-center gap-1">
              {custom && <AnswerFileButton uploads={uploads} index={index} disabled={busy} onOpen={clearTimer} />}
              <Menu>
                <MenuTrigger
                  disabled={busy}
                  render={
                    <Button
                      type="button"
                      size="sm"
                      variant="ghost"
                      className="size-7 p-0 text-secondary"
                      aria-label={t("More answer options")}
                      title={t("More answer options")}
                    />
                  }
                >
                  <Icon name="ellipsis" className="size-4" />
                </MenuTrigger>
                <MenuContent side="top" align="start">
                  {controlsSlot && <MenuItem onSelect={switchEditor}>{t("Write a follow-up")}</MenuItem>}
                  <MenuItem onSelect={() => send(DECLINE, t("The question was not declined."))}>
                    {t("Decline")}
                  </MenuItem>
                </MenuContent>
              </Menu>
            </div>
            {controlsSlot && <div ref={controls} data-question-controls="" className="flex items-center gap-1" />}
            {index > 0 && (
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => show(index - 1)}>
                {t("Previous")}
              </Button>
            )}
            {answerable && (
              <Button
                size="sm"
                variant="primary"
                aria-label={t(primary)}
                className="question-submit"
                disabled={busy || blocked || incomplete}
                onClick={() => advance(last)}
              >
                {t(primary.startsWith("Submit answer") ? "Submit" : primary === "Next question" ? "Next" : primary)}
              </Button>
            )}
            {onStop && (
              <Button
                size="sm"
                variant="primary"
                type="button"
                className="question-stop size-7 p-0"
                aria-label={t("Stop")}
                title={t("Stop generation")}
                disabled={busy}
                onClick={onStop}
              >
                <span aria-hidden className="size-2.5 rounded-[2px] bg-current" />
              </Button>
            )}
          </div>
        </div>
      )}
    </section>
  );
}

/** The field for typed text: the answer box of T3 Code's composer, or a one-line field for a value with a format. */
function Answer({
  ref,
  question,
  header,
  draft,
  secret,
  error,
  describedBy,
  disabled,
  onType,
  onKeyDown,
}: {
  ref: React.RefObject<HTMLInputElement | HTMLTextAreaElement | HTMLDivElement | null>;
  question: Question;
  header: string;
  draft: Draft;
  /** What a secret field held before the user stepped to another question. */
  secret: string;
  error: string;
  describedBy: string | undefined;
  disabled: boolean;
  onType: (text: string) => void;
  onKeyDown: (event: ReactKeyboardEvent<HTMLElement>) => void;
}) {
  const t = useTranslation();
  const own = question.typed !== question.id;
  const shared = {
    // Keep unsent answers out of the web view's session restore data on disk.
    autoComplete: "off",
    label: own ? t("Your own answer") : header,
    hideLabel: true,
    error: error || undefined,
    disabled,
    "aria-describedby": describedBy,
    "aria-required": question.required || undefined,
    onKeyDown,
    className:
      "border-0 bg-transparent px-3 text-sm shadow-none outline-none hover:border-transparent focus-visible:border-transparent",
  };
  const line = cn(shared.className, "min-h-11");
  // An uncontrolled field: React writes a controlled one's value into the DOM as an attribute.
  if (question.secret)
    return (
      <div className={FIELD}>
        <Input
          {...shared}
          ref={(node) => {
            ref.current = node;
            if (node && node.value !== secret) node.value = secret;
          }}
          type="password"
          autoCapitalize="off"
          autoCorrect="off"
          spellCheck={false}
          placeholder={t("Type your answer")}
          description={t("Hidden as you type and never saved in the conversation.")}
          onChange={(event) => onType(event.currentTarget.value)}
          className={line}
        />
      </div>
    );
  const { kind, format } = question;
  if (format === "date" || format === "date-time")
    return (
      <div className={FIELD}>
        <DateField
          ref={ref as React.RefObject<HTMLDivElement | null>}
          kind={format === "date" ? "date" : "datetime"}
          label={shared.label}
          hideLabel
          value={draft.text}
          onChange={onType}
          disabled={disabled}
          error={shared.error}
          describedBy={describedBy}
          onKeyDown={onKeyDown}
          className="min-h-11 rounded-none border-0 bg-transparent text-sm"
        />
      </div>
    );
  if (kind === "number" || format !== null)
    return (
      <div className={FIELD}>
        <Input
          {...shared}
          ref={ref as React.RefObject<HTMLInputElement | null>}
          type={kind === "number" ? "text" : format === "email" ? "email" : "url"}
          inputMode={kind === "number" ? (question.integer ? "numeric" : "decimal") : undefined}
          placeholder={t("Type your answer")}
          value={draft.text}
          onChange={(event) => onType(event.currentTarget.value)}
          className={line}
        />
      </div>
    );
  return (
    <div className={cn(FIELD, "question-entry")}>
      <GrowingTextarea
        {...shared}
        ref={ref as React.RefObject<HTMLTextAreaElement | null>}
        rows={1}
        placeholder={
          question.choices.length === 0
            ? t("Type your answer")
            : kind === "multi"
              ? t("Type your own answer to add it to the checked options")
              : t("Type your own answer, or leave this blank to use the selected option")
        }
        value={draft.text}
        onChange={(event) => onType(event.currentTarget.value)}
        className={cn(shared.className, "field-sizing-content max-h-40 min-h-11 resize-none py-3")}
      />
    </div>
  );
}

function GrowingTextarea(
  props: ComponentProps<typeof Textarea> & { ref: RefObject<HTMLTextAreaElement | null>; value: string },
) {
  useFieldHeight(props.ref, props.value);
  return <Textarea {...props} />;
}

/** A radio or a checkbox mark. The options are buttons, not radios: an arrow key on a radio group picks, and a pick
 * of a single choice moves the form on. */
function Mark({ box, checked }: { box: boolean; checked: boolean }) {
  return (
    <span
      aria-hidden
      className={cn(
        "grid size-4 flex-none place-items-center border",
        box ? "rounded-sm" : "rounded-full",
        checked ? "lit text-control-glyph" : "border-foreground/55 bg-background",
      )}
    >
      <span className={cn("grid transition-[scale] duration-(--duration-standard) ease-spring", !checked && "scale-0")}>
        {box ? <Icon name="check" className="size-3" /> : <span className="block size-1.5 rounded-full bg-current" />}
      </span>
    </span>
  );
}

const no = () => false;

function subscribeToFocus(onChange: () => void) {
  document.addEventListener("focusin", onChange);
  document.addEventListener("focusout", onChange);
  return () => {
    document.removeEventListener("focusin", onChange);
    document.removeEventListener("focusout", onChange);
  };
}

/** Whether `target` is a text field of the form, or of the composer the form sits over. */
function isAnswerBox(form: HTMLElement | null, target: Element | null) {
  const editable = target?.closest(EDITABLE);
  if (!form || !editable) return false;
  if (form.contains(editable)) return true;
  const composer = editable.closest('[data-slot="prompt-input"]');
  return composer !== null && (form.parentElement?.contains(composer) ?? false);
}

/** Whether a bare digit pressed on `target` is this form's: the focus is in its thread, or in no thread and this is
 * the first question on screen. Two threads side by side each keep their own keys. */
function ownsKeys(form: HTMLElement | null, target: Element | null) {
  if (!form) return false;
  const thread = target?.closest("[data-thread]");
  if (thread) return thread.contains(form);
  const shown = [...document.querySelectorAll<HTMLElement>("[data-question-form]")].find((other) =>
    other.checkVisibility(),
  );
  return shown === form;
}

/** Option+digit, and Control+digit on macOS, from `event.code`; the numpad is left out, since Alt+numpad enters
 * character codes on Windows. On macOS an Option+digit that types printable ASCII keeps typing. As T3 Code. */
function modifiedDigit(event: KeyboardEvent) {
  if (event.metaKey || event.shiftKey) return Number.NaN;
  const mac = /mac/i.test(navigator.platform);
  const option = event.altKey && !event.ctrlKey;
  const control = event.ctrlKey && !event.altKey && mac;
  if (!option && !control) return Number.NaN;
  if (option && mac && /^[!-/:-~]$/.test(event.key)) return Number.NaN;
  const match = /^Digit([1-9])$/.exec(event.code);
  return match ? Number(match[1]) : Number.NaN;
}
