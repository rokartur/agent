import { Popover, PopoverContent } from "@rokartur/ui/popover";
import { usePromptInput, type MenuHandle } from "@rokartur/ui/prompt-input";
import { useQuery } from "@tanstack/react-query";
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "./internationalization";
import { sessionAction } from "./ipc";

/** Path discovery belongs to the host of the conversation, including removal and its completion rules. */
export function WorkspaceCompletion({ session }: { session: string }) {
  const {
    text,
    files,
    caret,
    focused,
    disabled,
    textareaRef,
    setText,
    setCaret,
    setMenu,
    announce,
    t: kit,
  } = usePromptInput();
  const t = useTranslation();
  const [dismissed, dismiss] = useState<string>();
  const [index, select] = useState(0);
  const [query, request] = useState("");
  const [panel, setPanel] = useState<HTMLDivElement | null>(null);
  const id = useId();
  const prefix = /^\/workspace (?:add|remove) /.exec(text)?.[0];
  const wanted =
    !!prefix &&
    focused &&
    !disabled &&
    !files.length &&
    caret === text.length &&
    dismissed !== text &&
    !text.includes("\n");

  useEffect(() => {
    if (text !== dismissed) dismiss(undefined);
    if (!wanted) return;
    const debounce = setTimeout(() => {
      select(0);
      request(text);
    }, 100);
    return () => clearTimeout(debounce);
  }, [wanted, text, dismissed]);

  const suggestions = useQuery({
    queryKey: ["workspace-paths", session, query],
    queryFn: () => sessionAction(session, "workspace_paths", query),
    enabled: wanted && query === text,
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
  });
  const rows =
    wanted && query === text
      ? (suggestions.data?.choices.filter(
          (choice) => choice.command === prefix + choice.label && !/[\n\r\0]/.test(choice.label),
        ) ?? [])
      : [];
  const selected = Math.min(index, rows.length - 1);
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => panel,
    estimateSize: () => 32,
    overscan: 5,
    // Keep aria-activedescendant valid while the user scrolls independently of the selection.
    rangeExtractor(range) {
      const shown = defaultRangeExtractor(range);
      if (selected >= 0 && selected < range.startIndex && !shown.includes(selected)) shown.unshift(selected);
      else if (selected > range.endIndex && !shown.includes(selected)) shown.push(selected);
      return shown;
    },
  });
  const accept = (at: number) => {
    const choice = rows[at];
    const field = textareaRef.current;
    if (!choice || !field || field.value !== query) return;
    dismiss(choice.command);
    setText(choice.command);
    setCaret(choice.command.length);
    field.focus();
    requestAnimationFrame(() => {
      if (field.isConnected && field.value === choice.command)
        field.setSelectionRange(field.value.length, field.value.length);
    });
  };

  // Use PromptInput's menu contract so the focused textarea owns its ARIA relationships.
  // Escape must dismiss suggestions before the prompt can interpret it as stopping a turn.
  const key = useRef<MenuHandle["handleKey"]>(() => false);
  key.current = (event) => {
    if (
      !rows.length ||
      event.nativeEvent.isComposing ||
      event.nativeEvent.keyCode === 229 ||
      event.altKey ||
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      event.currentTarget.value !== query
    )
      return false;
    if (event.key === "Tab") accept(selected);
    else if (event.key === "Escape") dismiss(text);
    else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const to = (selected + (event.key === "ArrowDown" ? 1 : -1) + rows.length) % rows.length;
      select(to);
      virtual.scrollToIndex(to, { align: "auto" });
    } else return false;
    event.preventDefault();
    event.stopPropagation();
    return true;
  };

  const open = rows.length > 0;
  useLayoutEffect(() => {
    if (open) setMenu({ listId: id, activeId: id + "-" + selected, handleKey: (event) => key.current(event) });
  }, [open, id, selected, setMenu]);
  useLayoutEffect(() => {
    if (open) return () => setMenu(null);
  }, [open, setMenu]);
  useEffect(() => {
    if (open) announce(kit.suggestions(rows.length));
  }, [open, rows.length, announce, kit]);

  const field = textareaRef.current;
  if (!wanted || query !== text || !field || (!open && !suggestions.isError)) return null;
  // The prompt form scrolls and clips its children. The popover lives outside that form,
  // tracks it through resizing and leaves both focus and the insertion point in the editor.
  return (
    <Popover
      open
      modal={false}
      onOpenChange={(shown, details) => {
        if (!shown && details.reason === "escape-key") dismiss(text);
      }}
    >
      <PopoverContent
        anchor={field.form ?? field}
        side="top"
        align="start"
        container={field.ownerDocument.body}
        initialFocus="none"
        finalFocus="none"
        aria-label={t("Workspace directory suggestions")}
        className="flex w-(--anchor-width) max-w-(--available-width) min-w-0 flex-col p-1"
        // The SDK exposes --available-height only on the positioned element.
        style={{ maxHeight: "min(14rem, var(--available-height, 40vh))" }}
      >
        {suggestions.isError ? (
          <span role="alert" className="p-2 text-xs text-danger">
            {String(suggestions.error)}
          </span>
        ) : (
          <div
            id={id}
            role="listbox"
            aria-label={t("Workspace directories")}
            aria-activedescendant={id + "-" + selected}
            tabIndex={0}
            // A scrollable listbox needs a keyboard entry point in Safari. The editor
            // owns navigation, including Tab for accepting the highlighted directory.
            onFocus={() => field.focus({ preventScroll: true })}
            onMouseDown={(event) => event.preventDefault()}
            ref={setPanel}
            className="relative min-h-0 flex-auto overflow-y-auto"
          >
            <div className="relative" style={{ height: virtual.getTotalSize() }}>
              {virtual.getVirtualItems().map((item) => (
                <div
                  id={id + "-" + item.index}
                  role="option"
                  key={item.key}
                  aria-selected={item.index === selected}
                  aria-posinset={item.index + 1}
                  aria-setsize={rows.length}
                  className="absolute inset-x-0 top-0 h-8 cursor-pointer truncate rounded-lg px-2 leading-8 aria-selected:bg-surface-muted"
                  style={{ transform: "translateY(" + item.start + "px)" }}
                  onMouseMove={() => select(item.index)}
                  onClick={() => accept(item.index)}
                >
                  {rows[item.index].label}
                </div>
              ))}
            </div>
          </div>
        )}
      </PopoverContent>
    </Popover>
  );
}
