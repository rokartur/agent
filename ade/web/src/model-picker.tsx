import { useLayoutEffect, useRef, useState, type RefObject, type ReactNode } from "react";
import type { ConfigOption } from "./ipc";
import { composing, type CommandId } from "./keys";
import { useKeyContextValues } from "./keys-context";
import { Icon } from "./icon";
import { favoriteRows } from "./model-preferences";

type Choice = ConfigOption["choices"][number];
const menus = new Map<HTMLTextAreaElement, () => void>();
let control: ((id: CommandId) => void) | undefined;

export function isModelCommand(id: CommandId) {
  return id === "ade::PickModel" || id.startsWith("modelPicker.");
}

// TanStack's window dispatcher has already resolved the user's keybindings and context.
export function runModelCommand(id: CommandId, session?: string | null) {
  if (id !== "ade::PickModel") return control?.(id);
  for (const [field, toggle] of menus) {
    if (field.closest<HTMLElement>("[data-thread]")?.dataset.thread !== session || !field.getClientRects().length)
      continue;
    toggle();
    return;
  }
}

export function useModelMenu(field: RefObject<HTMLTextAreaElement | null>, enabled: boolean) {
  const [open, setOpen] = useState(false);
  useLayoutEffect(() => {
    const node = field.current;
    if (!node || !enabled) return;
    menus.set(node, () => {
      if (!open && (node.closest("[inert]") || document.querySelector("[aria-modal=true]"))) return;
      setOpen(!open);
      if (!open)
        requestAnimationFrame(() =>
          document.querySelector<HTMLInputElement>("[data-model-picker-content] input")?.focus(),
        );
    });
    return () => {
      menus.delete(node);
    };
  });
  return { open, onOpenChange: setOpen };
}

// The CLI supplies the provider before its account names and effective context.
// Other ACP adapters may supply only a namespaced model id.
export function modelProvider(choice: Choice) {
  const owner = choice.description?.split(" · ")[0]?.trim();
  return owner && /^[\w.-]+$/u.test(owner)
    ? owner
    : choice.value.split("/").length > 1
      ? choice.value.split("/")[0]
      : "Models";
}

type Props = {
  rows: Choice[];
  current: string;
  starred: ReadonlySet<string>;
  recent: readonly string[];
  /** `recent`: how many of the first rows are there for their recent use. */
  children: (rows: Choice[], recent: number) => ReactNode;
};

export function ModelBrowser({ rows, current, starred, recent, children }: Props) {
  useKeyContextValues({ modelPickerOpen: true });
  const search = useRef<HTMLInputElement>(null);
  const rail = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const [query, filter] = useState("");
  const names = [...new Set(rows.map(modelProvider))];
  const [provider, select] = useState(() => {
    const chosen = rows.find((row) => row.value === current);
    return chosen ? modelProvider(chosen) : (names[0] ?? "");
  });
  const selected = !provider || names.includes(provider) ? provider : names[0];
  const providers = ["", ...names];
  const match = query.trim().toLocaleLowerCase();
  const lead = match || selected ? null : favoriteRows(rows, recent, starred);
  const shown = lead
    ? [...lead.recent, ...lead.favorites]
    : rows.filter((row) =>
        match
          ? [row.name, row.value, row.description].some((text) => text?.toLocaleLowerCase().includes(match))
          : modelProvider(row) === selected,
      );
  const options = () => content.current?.querySelectorAll<HTMLElement>("[data-model-picker-row] [role=menuitemradio]");
  const change = (name: string) => {
    filter("");
    select(name);
    search.current?.focus();
  };
  useLayoutEffect(() => {
    const handle = (id: CommandId) => {
      if (id === "modelPicker.previousProvider" || id === "modelPicker.nextProvider") {
        const delta = id === "modelPicker.nextProvider" ? 1 : -1;
        change(providers[(providers.indexOf(selected) + delta + providers.length) % providers.length]);
      } else if (id.startsWith("modelPicker.jump.")) options()?.[Number(id.at(-1)) - 1]?.click();
    };
    control = handle;
    return () => {
      if (control === handle) control = undefined;
    };
  });
  return (
    <div
      className="flex items-start gap-1"
      data-model-picker-content=""
      onKeyDownCapture={(event) => {
        if (
          composing(event.nativeEvent) ||
          event.altKey ||
          event.metaKey ||
          event.ctrlKey ||
          !(event.target instanceof Element) ||
          !event.target.closest("[data-model-picker-row]")
        )
          return;
        if ((event.key === "ArrowLeft" && !event.shiftKey) || (event.key === "Tab" && event.shiftKey)) {
          event.preventDefault();
          event.stopPropagation();
          rail.current?.querySelector<HTMLButtonElement>("[aria-pressed=true]")?.focus();
        }
      }}
    >
      <div
        role="toolbar"
        aria-label="Model providers"
        aria-orientation="vertical"
        ref={rail}
        className="flex max-h-64 max-w-28 shrink-0 flex-col gap-1 overflow-y-auto border-r pr-1"
      >
        {providers.map((name, index) => (
          <button
            key={name}
            type="button"
            aria-label={name || "Favorites"}
            title={name || "Favorites"}
            className="min-h-7 truncate rounded-md px-2 text-left text-xs hover:bg-surface-muted aria-pressed:bg-surface-muted focus-visible:ring-2 focus-visible:ring-inset"
            aria-pressed={name === selected}
            tabIndex={name === selected ? 0 : -1}
            onClick={() => change(name)}
            onKeyDown={(event) => {
              if (composing(event.nativeEvent) || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey)
                return;
              if (event.key === "ArrowRight") search.current?.focus();
              else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
                const next = index + (event.key === "ArrowDown" ? 1 : -1);
                rail.current?.querySelectorAll("button")[(next + providers.length) % providers.length]?.focus();
              } else return;
              event.stopPropagation();
              event.preventDefault();
            }}
          >
            {name || <Icon name="star" className="size-4" />}
          </button>
        ))}
      </div>
      <div ref={content} className="min-w-0 flex-1">
        <input
          ref={search}
          type="text"
          aria-label="Search models"
          placeholder="Search models"
          className="w-full rounded-md border px-2 py-1 text-sm"
          value={query}
          onChange={(event) => filter(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Escape") return;
            event.stopPropagation();
            if (composing(event.nativeEvent) || event.altKey || event.metaKey || event.ctrlKey) return;
            if ((event.key === "ArrowLeft" && !event.shiftKey && !query) || (event.key === "Tab" && event.shiftKey)) {
              event.preventDefault();
              rail.current?.querySelector<HTMLButtonElement>("[aria-pressed=true]")?.focus();
            } else if (
              !event.shiftKey &&
              (event.key === "ArrowDown" || event.key === "ArrowUp" || event.key === "Enter")
            ) {
              event.preventDefault();
              const items = options();
              if (event.key === "Enter") {
                if (!event.repeat) items?.[0]?.click();
              } else items?.[event.key === "ArrowUp" ? items.length - 1 : 0]?.focus();
            }
          }}
        />
        {!shown.length && (
          <p role="status" className="p-2 text-xs text-muted">
            {match ? "No matching models." : "No recent or favorite models."}
          </p>
        )}
        {children(shown, lead?.recent.length ?? 0)}
      </div>
    </div>
  );
}
