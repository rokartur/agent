// The message field with its Markdown drawn live. The field stays the kit's textarea and holds the Markdown itself, so
// the agent gets exactly what was typed, and drafts, dictation and every test keep working on `textarea[name=message]`.
// A layer behind it draws the same characters with colour; the field's own text is transparent over it.
import { PromptInputTextarea, usePromptInput } from "@rokartur/ui/prompt-input";
import { useLayoutEffect, useRef, type ComponentProps, type ReactNode } from "react";
import { ComposerHighlight, HIGHLIGHT_LIMIT } from "./composer-highlight";
import { diffEdit, type Edit } from "./composer-markdown";
import type { KnownMentions } from "./composer-mentions";
import "./composer-editor.css";

/** Replaces `from..to` as typing would, so the field's undo takes it back; writes the value itself where it cannot. */
function replaceRange(field: HTMLTextAreaElement, from: number, to: number, insert: string) {
  const before = field.value;
  const expected = before.slice(0, from) + insert + before.slice(to);
  field.focus({ preventScroll: true });
  field.setSelectionRange(from, to);
  let done = false;
  // An editing command writes where the focus is. A field that could not take it (hidden, disabled) is written
  // directly, or the text would land in whatever field the user is in.
  if (field.ownerDocument.activeElement === field) {
    try {
      done = insert ? document.execCommand("insertText", false, insert) : document.execCommand("delete");
    } catch {
      done = false;
    }
  }
  if (done && field.value === expected) return;
  // No editing command took it. Whatever one left behind, the field gets the text it should have.
  field.setRangeText(expected, 0, field.value.length, "end");
  field.dispatchEvent(new Event("input", { bubbles: true }));
}

/** Gives the field the text and selection of `edit`, as one change. */
export function applyEdit(field: HTMLTextAreaElement, edit: Edit) {
  const change = diffEdit(field.value, edit.text);
  if (change) replaceRange(field, change.from, change.to, change.insert);
  field.setSelectionRange(edit.start, edit.end);
}

/** Writes `text` over `start..end` of the field and leaves the caret after it. */
export function insertAt(field: HTMLTextAreaElement, text: string, start: number, end: number) {
  replaceRange(field, start, end, text);
  field.setSelectionRange(start + text.length, start + text.length);
}

// What decides where each character of the field sits. The layer copies them from the field, so the appearance
// settings (font, size) and the kit's own classes reach both.
const MIRRORED = [
  "fontFamily",
  "fontSize",
  "fontWeight",
  "fontStyle",
  "fontStretch",
  "lineHeight",
  "letterSpacing",
  "wordSpacing",
  "tabSize",
  "textIndent",
  "textTransform",
  "textAlign",
  "paddingTop",
  "paddingRight",
  "paddingBottom",
  "paddingLeft",
  "borderTopWidth",
  "borderRightWidth",
  "borderBottomWidth",
  "borderLeftWidth",
] as const;

const SAMPLE = "The quick brown fox jumps over the lazy dog 0123456789 ąęłńóśźż ÀÉÎÕÜ жзийк —_*~[]()";
const slants = new Map<string, boolean>();

/**
 * Whether this font's italic is as wide as its upright, letter for letter. Only then can emphasis be slanted: the
 * layer must break its lines exactly where the field does.
 */
function slantKeepsWidth(layer: HTMLElement, font: string) {
  const known = slants.get(font);
  if (known !== undefined) return known;
  const probe = layer.ownerDocument.createElement("span");
  probe.style.cssText = "position:absolute;visibility:hidden;white-space:pre;inset-inline-start:0;top:0";
  probe.textContent = SAMPLE;
  layer.append(probe);
  const upright = probe.getBoundingClientRect().width;
  probe.style.fontStyle = "italic";
  const slanted = probe.getBoundingClientRect().width;
  probe.remove();
  const same = upright > 0 && Math.abs(upright - slanted) < 0.01;
  slants.set(font, same);
  return same;
}

/** Where the caret would be drawn at `index`: the top of its line in a copy of the field's text. */
function caretTop(field: HTMLTextAreaElement, index: number) {
  const mirror = field.ownerDocument.createElement("div");
  const style = getComputedStyle(field);
  for (const property of MIRRORED) mirror.style[property] = style[property];
  mirror.style.fontKerning = style.fontKerning;
  mirror.style.fontVariantLigatures = style.fontVariantLigatures;
  mirror.style.boxSizing = "border-box";
  mirror.style.position = "absolute";
  mirror.style.visibility = "hidden";
  mirror.style.top = "0";
  mirror.style.left = "-9999px";
  mirror.style.whiteSpace = "pre-wrap";
  mirror.style.overflowWrap = "break-word";
  mirror.style.width = `${field.clientWidth}px`;
  mirror.textContent = field.value.slice(0, index);
  const marker = field.ownerDocument.createElement("span");
  marker.textContent = "\u200b";
  mirror.append(marker);
  field.ownerDocument.body.append(mirror);
  const top = marker.offsetTop;
  mirror.remove();
  return top;
}

/**
 * Whether the caret is on the field's first or last row, rows a long line wraps into included: only there does an
 * arrow leave the text for the prompt history.
 */
export function caretOnEdge(field: HTMLTextAreaElement, edge: "start" | "end") {
  if (field.selectionStart !== field.selectionEnd) return false;
  const caret = field.selectionStart;
  const value = field.value;
  if (edge === "start" ? caret === 0 : caret === value.length) return true;
  // A line break between the caret and the edge settles it without measuring.
  if (edge === "start" ? value.lastIndexOf("\n", caret - 1) >= 0 : value.includes("\n", caret)) return false;
  return caretTop(field, caret) === caretTop(field, edge === "start" ? 0 : value.length);
}

type Props = ComponentProps<typeof PromptInputTextarea> & {
  /** Whether the Markdown is styled. Off, the field is a plain one. */
  rich: boolean;
  known: KnownMentions;
  /** Controls drawn over the field's corner. */
  children?: ReactNode;
};

export function ComposerEditor({ rich, known, children, ...field }: Props) {
  const { text, textareaRef } = usePromptInput("ComposerEditor");
  const root = useRef<HTMLDivElement>(null);
  const layer = useRef<HTMLDivElement>(null);
  const styled = rich && text.length <= HIGHLIGHT_LIMIT;

  useLayoutEffect(() => {
    const area = textareaRef.current;
    const drawn = layer.current;
    const box = root.current;
    if (!styled || !area || !drawn || !box) return;
    const place = () => {
      drawn.style.transform = `translateY(${-area.scrollTop}px)`;
    };
    const mirror = () => {
      const style = getComputedStyle(area);
      for (const property of MIRRORED) drawn.style[property] = style[property];
      // Without the scrollbar: the layer wraps where the field's text does.
      drawn.style.width = `${area.clientWidth}px`;
      const font = `${style.fontStyle} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
      box.dataset.italic = slantKeepsWidth(drawn, font) ? "slant" : "plain";
      place();
    };
    mirror();
    const observer = new ResizeObserver(mirror);
    observer.observe(area);
    area.addEventListener("scroll", place, { passive: true });
    area.addEventListener("focus", mirror);
    return () => {
      observer.disconnect();
      area.removeEventListener("scroll", place);
      area.removeEventListener("focus", mirror);
    };
    // The text is a dependency so a paste or a restored draft, which resize nothing at the field's height limit,
    // still place the layer where the field scrolled to.
  }, [styled, textareaRef, text]);

  return (
    <div ref={root} className="composer-editor" data-rich={styled ? "" : undefined}>
      {styled && (
        <div aria-hidden="true" className="composer-highlight">
          <div ref={layer} className="composer-highlight-text" dir="auto">
            <ComposerHighlight text={text} known={known} />
          </div>
        </div>
      )}
      <PromptInputTextarea {...field} />
      {children}
    </div>
  );
}
