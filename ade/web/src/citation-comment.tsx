// The comment on a citation, written in a panel beside the cited text or beside its chip, after T3 Code's
// `AssistantCitationCommentEditor` at 3f4e5a2. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent } from "@rokartur/ui/popover";
import { KbdGroup } from "@rokartur/ui/prompt-input";
import { Textarea } from "@rokartur/ui/textarea";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactElement } from "react";
import { isMac } from "./browser-keys";
import { CITATION_MAX_CHARS, type OpenComment } from "./composer-citations";
import { DictationControls, type DictationHandle } from "./dictation";
import { useTranslation } from "./internationalization";

export type CommentEnd = "save" | "send" | "beside" | "cancel";

export function CitationComment({
  comment,
  onEnd,
}: {
  comment: OpenComment;
  /** Closes the panel. `text` is null when nothing changed; `"beside"` leaves the focus to what was pressed. */
  onEnd: (how: CommentEnd, text: string | null) => void;
}) {
  const t = useTranslation();
  const help = useId();
  const input = useId();
  const was = comment.was ?? "";
  const [text, setText] = useState(was);
  const [asks, setAsks] = useState(false);
  const [field, setField] = useState<HTMLTextAreaElement | null>(null);

  const dictation = useRef<DictationHandle>(null);
  const changed = text.trim() !== was.trim();
  const long = text.trim().length > CITATION_MAX_CHARS;

  // The focus takes the selection off the cited text, so a highlight keeps it marked.
  useLayoutEffect(() => {
    if (!comment.cited) return;
    CSS.highlights.set("cited", new Highlight(comment.cited));
    return () => void CSS.highlights.delete("cited");
  }, [comment.cited]);
  useLayoutEffect(() => {
    if (!field) return;
    field.style.height = "auto";
    field.style.height = `${field.scrollHeight}px`;
  }, [field, text]);

  // A popover that mounts open does not apply its `initialFocus`.
  useEffect(() => field?.focus({ preventScroll: true }), [field]);

  const end = (how: CommentEnd) => {
    if (!long) onEnd(how, changed ? text : null);
  };
  const back = () => {
    setAsks(false);
    field?.focus();
  };
  const cancel = () => {
    if (dictation.current?.recording()) void dictation.current.cancel();
    else if (asks) back();
    else if (changed) setAsks(true);
    else onEnd("cancel", null);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    // React hands the key on to the composer, which the panel is drawn in.
    event.stopPropagation();
    const composes = event.nativeEvent.isComposing || event.keyCode === 229;
    if (event.key !== "Enter" || event.shiftKey || event.target !== field || composes) return;
    event.preventDefault();
    end(event.metaKey || event.ctrlKey ? "send" : "save");
  };

  return (
    <Popover
      open
      onOpenChange={(open, { reason }) => {
        if (open) return;
        if (reason === "escape-key") cancel();
        else if (reason === "outside-press") end("beside");
      }}
    >
      <PopoverContent
        anchor={{ getBoundingClientRect: () => comment.rect }}
        side="top"
        align="center"
        sideOffset={8}
        initialFocus="none"
        finalFocus="none"
        aria-label={t("Comment on selected text")}
        className="flex w-80 flex-col gap-1 p-2"
        onKeyDown={onKeyDown}
      >
        <Textarea
          ref={setField}
          id={input}
          label={t("Comment on selected text")}
          hideLabel
          rows={2}
          value={text}
          onChange={(event) => setText(event.target.value)}
          onFocus={(event) => {
            const { length } = event.currentTarget.value;
            event.currentTarget.setSelectionRange(length, length);
          }}
          placeholder={t("Add an optional comment…")}
          error={long ? t("Comments can contain up to 8,000 characters.") : undefined}
          aria-describedby={help}
          className="max-h-39 min-h-16 resize-none border-0 bg-transparent p-2 leading-5"
        />
        <span id={help} className="sr-only">
          {t("Enter to save the citation comment; Command/Ctrl+Enter to save and send; Shift+Enter for a new line.")}
        </span>
        <div className="flex flex-wrap items-center justify-end gap-1">
          {asks ? (
            <>
              <p role="alert" className="w-full px-2 text-sm/5">
                {t("Discard your comment?")}
              </p>
              <Button autoFocus size="sm" variant="ghost" onClick={back}>
                {t("Keep editing")}
              </Button>
              <Button size="sm" variant="danger" onClick={() => onEnd("cancel", null)}>
                {t("Discard")}
              </Button>
            </>
          ) : (
            <>
              <DictationControls ref={dictation} target={field} />
              <Button size="sm" variant="ghost" onClick={cancel}>
                {t("Cancel")}
              </Button>
              <Hint text={t("Save to composer")}>
                <Button size="sm" disabled={long} onClick={() => end("save")}>
                  {long ? t("Shorten comment") : t("Save")}
                  {!long && <KbdGroup keys="enter" className="text-accent-foreground" />}
                </Button>
              </Hint>
              <Hint text={t("Save and send")}>
                <Button size="sm" variant="secondary" disabled={long} onClick={() => end("send")}>
                  {t("Send")}
                  <KbdGroup keys={isMac() ? "mod+enter" : "ctrl+enter"} />
                </Button>
              </Hint>
            </>
          )}
        </div>
      </PopoverContent>
    </Popover>
  );
}

function Hint({ text, children }: { text: string; children: ReactElement }) {
  return (
    <TooltipRoot>
      <TooltipTrigger>{children}</TooltipTrigger>
      <TooltipContent>{text}</TooltipContent>
    </TooltipRoot>
  );
}
