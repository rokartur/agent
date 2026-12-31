// The bar over a selection in a reply (CHAT-65, CHAT-66, CHAT-67), as T3 Code's AssistantSelectionToolbar: Cite,
// Ask in side chat and Read from here, and Copy. A formula in the selection comes out as its TeX.
import { useEffect, useRef, type RefObject } from "react";
import { createPortal } from "react-dom";
import type { IconName } from "../icons";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { loadPrefs } from "./media-prefs";
import { CITATION_MAX } from "./transcript-model";

/** The rows a selection can quote: the agent's words, a report and the plan. */
export const CITABLE: ReadonlySet<string> = new Set(["text", "sent", "report", "plan"]);

export type Picked = {
  /** The shown index of the row the selection lies in. */
  index: number;
  text: string;
  /** From the selection's start to the end of its row's text: what "Read from here" reads. */
  rest: string;
  rect: { top: number; bottom: number; left: number; right: number };
  range: Range;
};

/** KaTeX renders a formula as many text nodes. A drag can start or end inside any one of them.
 * Keep the original selection on screen and expand only the range used for export. */
export function expandFormulaEdges(original: Range): Range {
  const formula = (node: Node) => {
    const root = node.getRootNode();
    // KaTeX lives inside the formula's shadow tree. closest() stops at its boundary.
    const element = root instanceof ShadowRoot ? root.host : node instanceof Element ? node : node.parentElement;
    return element?.closest("[data-tex]");
  };
  const range = original.cloneRange();
  if (range.collapsed) return range;
  const start = formula(original.startContainer);
  const end = formula(original.endContainer);
  if (start) range.setStartBefore(start);
  if (end) range.setEndAfter(end);
  return range;
}

/** The selection when it lies inside the quotable text of one row of `scroller`, or null. */
export function pickSelection(scroller: HTMLElement): Picked | null {
  const selection = document.getSelection();
  if (!selection || selection.isCollapsed || selection.rangeCount === 0) return null;
  const range = expandFormulaEdges(selection.getRangeAt(0));
  const source = sourceOf(range.startContainer, scroller);
  if (!source || source !== sourceOf(range.endContainer, scroller)) return null;
  const row = source.closest<HTMLElement>("[data-index]");
  if (!row || !CITABLE.has(row.dataset.row ?? "")) return null;
  const text = selectionText(range.cloneContents());
  if (!text) return null;
  const rest = document.createRange();
  rest.setStart(range.startContainer, range.startOffset);
  rest.setEnd(source, source.childNodes.length);
  const fragment = rest.cloneContents();
  if (loadPrefs().skipCodeBlocks) {
    for (const pre of fragment.querySelectorAll("pre,.transcript-code")) pre.remove();
  }
  const box = range.getBoundingClientRect();
  return {
    index: Number(row.dataset.index),
    text,
    rest: selectionText(fragment),
    rect: { top: box.top, bottom: box.bottom, left: box.left, right: box.right },
    range,
  };
}

function sourceOf(node: Node, scroller: HTMLElement) {
  const element = node instanceof Element ? node : node.parentElement;
  const source = element?.closest<HTMLElement>("[data-cite-source]");
  return source && scroller.contains(source) ? source : null;
}

const BLOCKS = new Set(["P", "DIV", "LI", "PRE", "H1", "H2", "H3", "H4", "H5", "H6", "BLOCKQUOTE", "TR", "UL", "OL"]);

/** The text of a selection's contents, lines kept, with each formula as `$TeX$` or `$$TeX$$` and no controls. */
export function selectionText(fragment: Node) {
  const parts: string[] = [];
  const walk = (node: Node) => {
    if (node.nodeType === Node.TEXT_NODE) {
      parts.push(node.textContent ?? "");
      return;
    }
    const element = node instanceof Element ? node : null;
    if (element) {
      if (element.matches("button, [aria-hidden='true'], .sr-only, [data-find-ignore]")) return;
      const tex = element.getAttribute("data-tex");
      if (tex !== null) {
        parts.push(element.hasAttribute("data-display") ? `\n$$\n${tex}\n$$\n` : `$${tex}$`);
        return;
      }
      if (element.tagName === "BR") {
        parts.push("\n");
        return;
      }
      if ((element.tagName === "TD" || element.tagName === "TH") && element.previousElementSibling) parts.push("\t");
    }
    const block = element !== null && BLOCKS.has(element.tagName);
    if (block) parts.push("\n");
    for (const child of node.childNodes) walk(child);
    if (block) parts.push("\n");
  };
  walk(fragment);
  return parts
    .join("")
    .replace(/[ \t]+\n/g, "\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

export type SelectionActions = {
  /** Without it there is no Cite; false when the composer took no citation. */
  onCite?: () => void;
  onAskInSideChat?: () => void;
  onReadFrom?: () => void;
  onCopy: () => void;
  onDismiss: () => void;
};

/** T3 Code's toolbar over the selection, in a portal: a press on it keeps the selection; Escape closes it. */
export function SelectionToolbar({
  picked,
  actions,
  toolbarRef,
}: {
  picked: Picked;
  actions: SelectionActions;
  toolbarRef: RefObject<HTMLDivElement | null>;
}) {
  const t = useTranslation();
  const tooLong = picked.text.length > CITATION_MAX;
  const above = picked.rect.top > 56;
  const center = (picked.rect.left + picked.rect.right) / 2;
  const left = Math.min(Math.max(center, 160), Math.max(160, window.innerWidth - 160));
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    toolbarRef.current = ref.current;
    return () => {
      toolbarRef.current = null;
    };
  }, [toolbarRef]);
  return createPortal(
    <div
      ref={ref}
      role="toolbar"
      aria-label="Selection actions"
      className="fixed z-50 flex -translate-x-1/2 flex-wrap gap-0.5 rounded-lg border border-border bg-surface-raised p-1 text-foreground shadow-lg"
      style={{
        left,
        top: above ? picked.rect.top - 8 : picked.rect.bottom + 8,
        translate: above ? "0 -100%" : undefined,
      }}
      onPointerDown={(event) => event.preventDefault()}
      onKeyDown={(event) => {
        event.stopPropagation();
        if (event.key === "Escape" && !event.nativeEvent.isComposing) {
          event.preventDefault();
          actions.onDismiss();
        }
      }}
    >
      {actions.onCite && (
        <ToolbarButton
          icon="quote"
          label={tooLong ? "Shorten selection" : "Cite"}
          name={tooLong ? "Selection is too long to cite" : "Cite selection in composer"}
          disabled={tooLong}
          onClick={actions.onCite}
        />
      )}
      {actions.onAskInSideChat && (
        <ToolbarButton
          icon="message-circle"
          label="Ask in side chat"
          disabled={tooLong}
          onClick={actions.onAskInSideChat}
        />
      )}
      {actions.onReadFrom && <ToolbarButton icon="volume-2" label="Read from here" onClick={actions.onReadFrom} />}
      <ToolbarButton icon="copy" label={t("Copy")} onClick={actions.onCopy} />
    </div>,
    document.body,
  );
}

function ToolbarButton({
  icon,
  label,
  name,
  disabled,
  onClick,
}: {
  icon: IconName;
  label: string;
  name?: string;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-label={name}
      disabled={disabled}
      onClick={onClick}
      className="inline-flex h-7 items-center gap-1.5 rounded-md px-2 text-xs text-secondary hover:bg-surface-muted hover:text-foreground disabled:opacity-50"
    >
      <Icon name={icon} className="size-3.5" />
      {label}
    </button>
  );
}
