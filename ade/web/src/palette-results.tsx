import {
  CommandPaletteItem,
  CommandPaletteGroupLabel,
  CommandPaletteEmpty,
  useCommandPalette,
} from "@rokartur/ui/command-palette";
import { useLayoutEffect } from "react";
import type { Entry } from "./palette-model";

export function PaletteResults({
  queryChanged,
  back,
  warning,
}: {
  queryChanged: (query: string) => void;
  back?: () => void;
  warning?: boolean;
}) {
  const { state } = useCommandPalette();
  const { query, inputRef, filtered, safeActiveIndex, inputId } = state;
  useLayoutEffect(() => queryChanged(query), [query, queryChanged]);
  useLayoutEffect(() => {
    const input = inputRef.current;
    if (!input) return;
    const intercept = (event: KeyboardEvent) => {
      if (event.isComposing) return;
      if (event.key === "Backspace" && !query && back) {
        event.preventDefault();
        event.stopPropagation();
        back();
        return;
      }
      if (event.key === "Enter" && (filtered[safeActiveIndex < 0 ? 0 : safeActiveIndex] as Entry | undefined)?.reason) {
        event.preventDefault();
        event.stopPropagation();
      }
    };
    input.addEventListener("keydown", intercept);
    return () => input.removeEventListener("keydown", intercept);
  }, [back, query, inputRef, filtered, safeActiveIndex]);
  return (
    <>
      {back && (
        <button
          type="button"
          className="self-start px-4 py-1 text-xs text-secondary hover:text-foreground"
          onClick={back}
        >
          ← Back
        </button>
      )}
      <div
        ref={state.listRef}
        id={inputId + "-results"}
        role="listbox"
        aria-label="Results"
        className="relative max-h-[min(342px,54dvh)] overflow-auto overscroll-contain px-2 py-1.5"
      >
        {!filtered.length && <CommandPaletteEmpty />}
        {[...state.groups].map(([group, rows]) => (
          <div key={group} role="group" aria-label={group} className="[&+&]:mt-1.5">
            <CommandPaletteGroupLabel>{group}</CommandPaletteGroupLabel>
            {rows.map(({ item, index }) => {
              const { reason, submenu } = item as Entry;
              return (
                <CommandPaletteItem
                  key={item.id}
                  item={{ ...item, description: reason ?? item.description, shortcut: submenu ? "›" : item.shortcut }}
                  index={index}
                  disabled={!!reason}
                  aria-disabled={!!reason}
                  aria-haspopup={submenu ? "listbox" : undefined}
                  title={reason}
                  className="disabled:cursor-not-allowed disabled:opacity-60"
                />
              );
            })}
          </div>
        ))}
      </div>
      {warning && (
        <p role="status" className="px-3 text-xs text-secondary">
          Some sessions could not be searched.
        </p>
      )}
      <footer className="flex flex-wrap gap-3 border-t border-border px-3 py-2 text-xs text-secondary">
        <span>↑ ↓ Navigate</span>
        <span>↵ Select</span>
        {back && <span>⌫ Back</span>}
        <span>Esc Close</span>
      </footer>
    </>
  );
}
