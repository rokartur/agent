import { ContextMenuPanel, ContextMenuRoot, type ContextMenuItem } from "@rokartur/ui/context-menu";
import type { Terminal } from "@xterm/xterm";
import { useState, type ReactNode } from "react";
import { notify } from "./add-project-toasts";
import { quoteBlocks, quoteMarkdown, type QuoteBlock } from "./composer-citations";
import { ContextTarget } from "./context-target";
import { Icon } from "./icon";

type Selection = { text: string; first: number; last: number };

function selection(term: Terminal): Selection | undefined {
  const range = term.getSelectionPosition();
  if (!range) return;
  const text = term.getSelection().replaceAll("\r\n", "\n");
  if (!text.trim()) return;
  return { text, first: range.start.y + 1, last: Math.max(range.start.y + 1, range.end.y + (range.end.x ? 1 : 0)) };
}

// Keep the selected text with the draft so it survives switching sessions and closing the PTY.
// Quote every line, including blank lines and lines beginning with slash commands.
export function terminalQuote({ text, first, last }: Selection) {
  const range = first === last ? "line " + first : "lines " + first + "–" + last;
  return quoteMarkdown("Terminal output (" + range + "):\n" + text);
}

export function TerminalContextInlineChip({ text, remove }: { text: string; remove: (block: QuoteBlock) => void }) {
  if (!text.includes("> Terminal output (")) return null;
  return quoteBlocks(text).map((block) => {
    const label = /^> (Terminal output \(lines? \d+(?:–\d+)?\)):\n/u.exec(block.markdown)?.[1];
    if (!label) return null;
    return (
      <span
        key={block.start}
        data-chip="terminal"
        className="composer-chip inline-flex h-6 items-center gap-1 rounded-full border border-border px-2 text-xs text-secondary"
      >
        <Icon name="square-terminal" className="size-3.5" />
        {label}
        <button
          type="button"
          aria-label={"Remove " + label}
          className="rounded-full hover:bg-surface-muted"
          onClick={() => remove(block)}
        >
          <Icon name="close" className="size-3" />
        </button>
      </span>
    );
  });
}

export function TerminalMenu({
  term,
  add,
  children,
}: {
  term: Terminal;
  add?: (markdown: string) => void;
  children: ReactNode;
}) {
  // Snapshot once when the menu opens. A live program can redraw its selection before the user chooses an action.
  const [picked, setPicked] = useState<Selection>();
  const items: ContextMenuItem[] = [
    {
      id: "add-to-chat",
      label: "Add to chat",
      disabled: !picked || !add,
      onSelect: () => {
        if (picked) add?.(terminalQuote(picked));
      },
    },
    {
      id: "copy",
      label: "Copy",
      disabled: !picked,
      onSelect: () => {
        if (picked)
          void navigator.clipboard
            .writeText(picked.text)
            .catch(() => notify({ type: "warning", title: "Could not copy the terminal selection." }));
      },
    },
    {
      id: "paste",
      label: "Paste",
      disabled: term.options.disableStdin,
      onSelect: () => {
        void navigator.clipboard
          .readText()
          .then((text) => {
            if (term.element?.isConnected && !term.options.disableStdin) term.paste(text);
          })
          .catch(() => notify({ type: "warning", title: "Could not paste into the terminal." }));
      },
    },
    { id: "select-all", label: "Select all", onSelect: () => term.selectAll() },
    { id: "scroll-to-bottom", label: "Scroll to bottom", onSelect: () => term.scrollToBottom() },
  ];
  return (
    <ContextMenuRoot label="Terminal" items={items}>
      <ContextTarget>
        {(target) => (
          <div
            {...target}
            className="contents"
            onContextMenuCapture={() => setPicked(selection(term))}
            onKeyDownCapture={(event) => {
              if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) setPicked(selection(term));
              target.onKeyDownCapture?.(event);
            }}
          >
            {children}
          </div>
        )}
      </ContextTarget>
      <ContextMenuPanel />
    </ContextMenuRoot>
  );
}
