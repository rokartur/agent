// The message field and what its keys do, after T3 Code's `ChatComposer.tsx` and `ComposerPromptEditorTiptap.tsx` at
// 3f4e5a2: Enter by the send key in effect, Markdown as it is typed, the prompt history on the arrows, the stash and
// the queue on their keys, a predicted prompt as ghost text, and a large paste as a text attachment.
import { Kbd } from "@rokartur/ui/kbd";
import { usePromptInput } from "@rokartur/ui/prompt-input";
import { useRef, useState, type ClipboardEvent, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { CodeLanguagePicker } from "./composer-code-language";
import { ComposerEditor, applyEdit, caretOnEdge, insertAt } from "./composer-editor";
import {
  historyDirection,
  historyEntries,
  stepHistory,
  type HistoryPosition,
  type PromptHistory,
} from "./composer-history";
import { createKillRing, isUndoKey, lineEdit, yankEdit } from "./composer-line-keys";
import { PASTE_REJECTED, pasteDisposition, pastedFileName } from "./composer-limits";
import {
  continueBlock,
  enterAtFence,
  fenceAt,
  indentLines,
  languageOfInfo,
  setFenceLanguage,
  surround,
} from "./composer-markdown";
import type { KnownMentions } from "./composer-mentions";
import { VIM_START, vimKey, vimNormal, vimOnTags } from "./composer-vim";
import { expandPastes, pasteAt, pasteEdit, pasteKey, wholeTags, type Pastes } from "./composer-pastes";
import { PastePreview } from "./composer-paste-preview";
import { enterIntent, isEditQueuedKey, isStashKey, type EnterIntent, type SendShortcut } from "./composer-send";
import { sortDropped } from "./file-drop";
import { useTranslation } from "./internationalization";
import { copiedFiles } from "./ipc";
import { copiedForMessage, hidesFiles } from "./question-files";

/** The ways Enter sends: as the setting says, the other follow-up, or with what happens to the window after. */
export type SendIntent = Extract<
  NonNullable<EnterIntent>,
  "send" | "alternate" | "background" | "new" | "next" | "now"
>;

type Props = {
  /** Whether Markdown is styled and edited as it is typed. */
  rich: boolean;
  known: KnownMentions;
  placeholder: string;
  shortcut: SendShortcut;
  mac: boolean;
  /** A turn runs, or a message is on its way. */
  working: boolean;
  served?: boolean;
  /** The session has no history yet. */
  pristine: boolean;
  /** Messages waiting in the window's queue. */
  queued: number;
  /** What the `[Pasted text]` tags of the field stand for. */
  pastes: Pastes;
  /** A queued message is open in the field. */
  editing: boolean;
  /** The agent waits for an answer. */
  request: boolean;
  /** The prompt the agent expects next: ghost text in an empty field. */
  suggestion?: string | null;
  onSuggestion?: (outcome: "accepted" | "dismissed") => void;
  /** The thread's sent prompts, read when an arrow asks for them. Without it the arrows only move the caret. */
  history?: () => PromptHistory;
  onBackground?: () => void;
  onSend: (intent: SendIntent) => void;
  onSteerQueued: () => void;
  onEditQueued: () => void;
  onStash: () => void;
  onStop: () => void;
  report: (error: unknown) => void;
  /** The CLI's `editor_mode` is vim. */
  vim?: boolean;
  children?: ReactNode;
};

const plainKey = (event: KeyboardEvent) => !event.shiftKey && !event.altKey && !event.metaKey && !event.ctrlKey;

/** The key as the rules of `composer-send.ts` and `composer-history.ts` read it. */
const keyOf = (event: globalThis.KeyboardEvent, repeat = event.repeat) => ({
  key: event.key,
  code: event.code,
  shiftKey: event.shiftKey,
  altKey: event.altKey,
  metaKey: event.metaKey,
  ctrlKey: event.ctrlKey,
  isComposing: event.isComposing,
  keyCode: event.keyCode,
  repeat,
});

/** A chord's second key comes within this time, as in `cli/src/tui/keybindings.rs`. */
const CHORD_MS = 1000;
const plainControl = (event: globalThis.KeyboardEvent, code: string, key: string) =>
  event.ctrlKey &&
  !event.shiftKey &&
  !event.altKey &&
  !event.metaKey &&
  (/^[a-z]$/iu.test(event.key) ? event.key.toLowerCase() === key : event.code === code);

export function ComposerField({
  rich,
  known,
  placeholder,
  shortcut,
  mac,
  working,
  served,
  pristine,
  queued,
  pastes,
  editing,
  request,
  suggestion,
  onSuggestion,
  history,
  onBackground,
  onSend,
  onSteerQueued,
  onEditQueued,
  onStash,
  onStop,
  report,
  vim: vimOn = false,
  children,
}: Props) {
  const t = useTranslation();
  const prompt = usePromptInput("ComposerField");
  const { text, caret, files, textareaRef } = prompt;
  // The predicted prompt shows only in a composer at rest: empty, with no turn running and nothing being edited.
  const ghost = suggestion && !text && files.length === 0 && !working && !editing && !request ? suggestion : null;
  const fence = rich ? fenceAt(text, Math.min(caret, text.length)) : null;

  const paste = pasteAt(text, Math.min(caret, text.length), Math.min(caret, text.length), pastes);
  const [kills] = useState(() => createKillRing(pastes));
  // Until when Ctrl+S after Ctrl+X means "send now", as in the CLI.
  const chord = useRef(0);

  // Where the arrows are in the thread's prompts. It holds only while the field shows the prompt it was given.
  const position = useRef<HistoryPosition | null>(null);
  const reading = useRef(false);
  const show = (field: HTMLTextAreaElement, step: { position: HistoryPosition | null; text: string }) => {
    position.current = step.position;
    applyEdit(field, { text: step.text, start: step.text.length, end: step.text.length });
  };
  /** Steps through the sent prompts; false when the arrow is the caret's. */
  const recall = (field: HTMLTextAreaElement, direction: "backward" | "forward") => {
    if (!history) return false;
    const source = history();
    const current = field.value;
    const step = stepHistory({
      direction,
      entries: historyEntries(source.entries),
      position: position.current,
      current,
    });
    if (step) {
      show(field, step);
      return true;
    }
    // At the oldest prompt the thread holds: one page of older ones per press, then the step, if the field still
    // shows what it showed.
    const atOldest = current === "" || position.current?.recalled === current;
    if (direction !== "backward" || !source.earlier || !atOldest) return false;
    if (reading.current) return true;
    reading.current = true;
    void source
      .earlier()
      .then(() => {
        const now = textareaRef.current;
        if (!now || now.value !== current) return;
        const again = stepHistory({
          direction,
          entries: historyEntries(history().entries),
          position: position.current,
          current,
        });
        if (again) show(now, again);
      })
      .catch(report)
      .finally(() => {
        reading.current = false;
      });
    return true;
  };

  const [vim, setVim] = useState(VIM_START);
  const normal = vimOn && vim.mode === "normal";

  const accept = () => {
    const field = textareaRef.current;
    if (!field || !ghost) return;
    applyEdit(field, { text: ghost, start: ghost.length, end: ghost.length });
    onSuggestion?.("accepted");
  };

  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    const native = event.nativeEvent;
    // While an input method composes, every key is its own.
    if (native.isComposing || native.keyCode === 229) return;
    const field = event.currentTarget;
    const { value, selectionStart: start, selectionEnd: end } = field;
    const take = () => event.preventDefault();
    if (normal) {
      const command = event.altKey || event.metaKey || event.ctrlKey;
      const step = command
        ? null
        : vimOnTags(pastes, vim, value, start, (...at) => vimKey(at[0], event.key, at[1], at[2]));
      setVim(step?.vim ?? { ...vim, pending: "" });
      if (step) {
        take();
        if (step.undo) document.execCommand("undo");
        else if (step.edit) applyEdit(field, step.edit);
        return;
      }
    }
    const vimEnter = normal && event.key === "Enter" && plainKey(event);
    // An open menu has the keys that steer it. In NORMAL mode the message is no longer being typed.
    if (!normal && prompt.menu?.handleKey(event)) return;
    if (vimOn && !normal && event.key === "Escape" && plainKey(event)) {
      take();
      // Only the next Escape, from NORMAL mode, is the page's.
      event.stopPropagation();
      const step = vimOnTags(pastes, vim, value, start, vimNormal);
      setVim(step.vim);
      if (step.edit) applyEdit(field, step.edit);
      return;
    }

    const live = !!served && working && !request && !editing;
    const armed = performance.now() < chord.current;
    if (native.key !== "Control") chord.current = 0;
    if (live && plainControl(native, "KeyX", "x")) {
      // With a selection it is the platform's Cut, and starts nothing.
      if (start === end) chord.current = performance.now() + CHORD_MS;
      return;
    }
    if (armed && plainControl(native, "KeyS", "s")) {
      take();
      onSend("now");
      return;
    }

    const editLine = lineEdit(native, value, start, end, pastes);
    if (editLine) {
      take();
      kills.push(editLine.killed ?? "");
      applyEdit(field, editLine);
      return;
    }
    const yanked = yankEdit(native, kills, value, start, end);
    if (yanked) {
      take();
      applyEdit(field, yanked);
      return;
    }
    if (isUndoKey(native)) {
      take();
      document.execCommand("undo");
      return;
    }
    const atTag = pasteKey(native, value, start, end, pastes);
    if (atTag) {
      if (!atTag.keep) take();
      if (atTag.text === value) field.setSelectionRange(atTag.start, atTag.end);
      else applyEdit(field, atTag);
      return;
    }

    if (ghost && plainKey(event)) {
      if (event.key === "Tab" || event.key === "ArrowRight") {
        take();
        accept();
        return;
      }
      if (event.key === "Escape") {
        take();
        onSuggestion?.("dismissed");
        return;
      }
    }

    // composer.stash. A held key stashes once and never reaches the page's own mod+S.
    if (isStashKey(keyOf(native, false), mac)) {
      take();
      if (!native.repeat) onStash();
      return;
    }

    // thread.editQueuedMessage, from the start of the field: elsewhere alt+ArrowUp is the caret's.
    if (queued > 0 && !editing && start === 0 && end === 0 && isEditQueuedKey(keyOf(native))) {
      take();
      onEditQueued();
      return;
    }

    const direction = historyDirection(keyOf(native));
    if (direction && history && files.length === 0 && !request && !editing) {
      if (caretOnEdge(field, direction === "backward" ? "start" : "end") && recall(field, direction)) {
        take();
        return;
      }
    }
    if (direction && native.ctrlKey) {
      // Away from the edge, or with nothing to recall, they move the caret by a row as the arrows do.
      take();
      getSelection()?.modify("move", direction, "line");
      return;
    }

    if (direction === "forward" && !value && !files.length && !request && !editing && onBackground) {
      take();
      if (!native.repeat) onBackground();
      return;
    }

    const intent = enterIntent(keyOf(native), {
      // As in the CLI, Enter in NORMAL mode sends whatever the send key is.
      shortcut: vimEnter ? "enter" : shortcut,
      prompt: value,
      working,
      pristine,
      coarse: typeof matchMedia === "function" && matchMedia("(pointer: coarse)").matches,
      mac,
      queued,
      live,
    });
    if (intent === "swallow") {
      take();
      return;
    }
    if (intent === "steer-queued") {
      take();
      onSteerQueued();
      return;
    }
    if (intent === "newline") {
      // A list goes on, a code block keeps its indentation; anywhere else the field breaks the line itself.
      const edit = rich ? (enterAtFence(value, start, end) ?? continueBlock(value, start, end)) : null;
      if (edit) {
        take();
        applyEdit(field, edit);
      } else if (event.metaKey || event.ctrlKey || event.altKey) {
        // With a command key down the field would send: the line break is written here instead.
        take();
        insertAt(field, "\n", start, end);
      }
      return;
    }
    if (intent !== null) {
      // Enter alone at a code block edits the block: opens it, goes on in it, leaves it. It never sends from there.
      const edit = intent === "send" && rich && plainKey(event) && !vimEnter ? enterAtFence(value, start, end) : null;
      take();
      if (vimEnter) setVim({ ...vim, mode: "insert", pending: "" });
      if (edit) applyEdit(field, edit);
      else onSend(intent);
      return;
    }

    if (rich && event.key === "Tab" && !event.altKey && !event.metaKey && !event.ctrlKey) {
      const edit = indentLines(value, start, end, event.shiftKey);
      if (edit) {
        take();
        applyEdit(field, edit);
        return;
      }
    }
    if (rich && start !== end && event.key.length === 1 && !event.altKey && !event.metaKey && !event.ctrlKey) {
      const edit = surround(value, start, end, event.key);
      if (edit) {
        take();
        applyEdit(field, edit);
        return;
      }
    }

    // The CLI stops even with a newer draft. Other agents reserve Escape for an empty field.
    if (
      event.key === "Escape" &&
      plainKey(event) &&
      !native.repeat &&
      working &&
      (served || (!value.trim() && files.length === 0))
    ) {
      take();
      onStop();
    }
  };

  const onPaste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    const data = event.clipboardData;
    const field = event.currentTarget;
    if (data.files.length > 0) {
      const { files, folders } = sortDropped(data);
      // Pasted files are attached by the field itself, which would attach a folder as a file that cannot be read.
      if (!folders.length) return;
      event.preventDefault();
      if (files.length) prompt.addFiles(files);
      else
        void copiedFiles().then((paths) => insertAt(field, paths.join(" "), field.selectionStart, field.selectionEnd));
      return;
    }
    if (hidesFiles(data)) {
      event.preventDefault();
      void copiedForMessage().then(({ files, paths }) => {
        if (files.length) prompt.addFiles(files);
        if (paths.length) insertAt(field, paths.join(" "), field.selectionStart, field.selectionEnd);
      });
      return;
    }
    const plain = data.getData("text/plain");
    const { value, selectionStart: start, selectionEnd: end } = field;
    const length = (part: string) => expandPastes(part, pastes).length;
    const disposition = pasteDisposition({
      text: plain,
      valueLength: length(value),
      selection: { start: length(value.slice(0, start)), end: length(value.slice(0, end)) },
      attachments: files.length,
    });
    if (disposition === "inline") {
      const edit = pasteEdit({ text: value, start, end }, plain, pastes);
      if (!edit) {
        const over = wholeTags(value, start, end, pastes);
        if (over.start !== start || over.end !== end) field.setSelectionRange(over.start, over.end);
        return;
      }
      event.preventDefault();
      insertAt(field, edit.insert, edit.start, edit.end);
      return;
    }
    event.preventDefault();
    if (disposition === "reject") {
      report(`${t(PASTE_REJECTED.title)}. ${t(PASTE_REJECTED.description)}`);
      return;
    }
    const name = pastedFileName(files.map((file) => file.name));
    prompt.addFiles([new File([plain], name, { type: "text/plain;charset=utf-8" })], { pasted: plain });
  };

  // Copy and Cut hand over the pasted text: its tag means nothing in another field.
  const onCopy = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    const field = event.currentTarget;
    const { value, selectionStart, selectionEnd } = field;
    if (selectionStart === selectionEnd) return;
    const { start, end } = wholeTags(value, selectionStart, selectionEnd, pastes);
    const shown = value.slice(start, end);
    const full = expandPastes(shown, pastes);
    if (full === shown) return;
    event.preventDefault();
    event.clipboardData.setData("text/plain", full);
    if (event.type === "cut") insertAt(field, "", start, end);
  };

  const onDoubleClick = (event: MouseEvent<HTMLTextAreaElement>) => {
    const field = event.currentTarget;
    const at = pasteAt(field.value, field.selectionStart, field.selectionEnd, pastes);
    if (at) insertAt(field, at.text, at.start, at.end);
  };

  return (
    <>
      {paste && <PastePreview text={paste.text} />}
      <ComposerEditor
        rich={rich}
        known={known}
        placeholder={ghost ?? placeholder}
        data-suggestion={ghost ? "" : undefined}
        onKeyDown={onKeyDown}
        onPaste={onPaste}
        onCopy={onCopy}
        onCut={onCopy}
        onDoubleClick={onDoubleClick}
      >
        {fence && (
          <div className="composer-code-language-slot">
            <CodeLanguagePicker
              language={languageOfInfo(fence.info)}
              disabled={prompt.disabled}
              onChange={(language) => {
                const field = textareaRef.current;
                if (!field) return;
                const edit = setFenceLanguage(field.value, Math.min(caret, field.value.length), language);
                if (edit) applyEdit(field, edit);
              }}
            />
          </div>
        )}
        {ghost && (
          // The field's placeholder says the same words to a screen reader; these are the ones that are painted, so
          // the key can follow them.
          <div className="composer-suggestion" dir="auto">
            <span aria-hidden="true">{ghost}</span>
            <button
              type="button"
              tabIndex={-1}
              aria-label={t("Use suggested prompt")}
              // The field keeps the focus: the click only fills it.
              onPointerDown={(event) => event.preventDefault()}
              onClick={accept}
            >
              <Kbd aria-hidden="true">⇥ Tab</Kbd>
            </button>
          </div>
        )}
        {vimOn && (
          <p role="status" aria-label={t("Vim mode")} className="composer-vim">
            {normal ? "-- NORMAL --" : "-- INSERT --"}
          </p>
        )}
        {children}
      </ComposerEditor>
    </>
  );
}
