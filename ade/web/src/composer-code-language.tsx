// The language of the code block the caret is in, after T3 Code's `ComposerCodeBlockLanguagePicker.tsx` at 3f4e5a2:
// a button that names it and a searchable list that rewrites the block's opening fence.
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { RowLight } from "@rokartur/ui/row-light";
import { SearchField } from "@rokartur/ui/search-field";
import { useId, useState } from "react";
import { CODE_LANGUAGES, codeLanguageEntry, codeLanguageLabel, filterCodeLanguages } from "./composer-markdown";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";

const PLAIN = msg("Plain text");

/** The list as the picker shows it: T3 Code's languages, with the block's own language first when it is none of them. */
export function languageChoices(language: string, query: string) {
  const current = codeLanguageEntry(language)?.id ?? language;
  const known = CODE_LANGUAGES.some((entry) => entry.id === current);
  const matches = filterCodeLanguages(query);
  const own = { id: current, label: current };
  const shown = known || !current.toLowerCase().includes(query.trim().toLowerCase()) ? matches : [own, ...matches];
  return { current, items: shown };
}

export function CodeLanguagePicker({
  language,
  disabled,
  onChange,
}: {
  /** The first word of the block's info string; empty for plain text. */
  language: string;
  disabled?: boolean;
  onChange: (language: string) => void;
}) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [picked, pick] = useState(0);
  const listId = useId();
  const { current, items } = languageChoices(language, query);
  const label = codeLanguageLabel(language) || t(PLAIN);
  const active = Math.min(picked, items.length - 1);
  const choose = (id: string) => {
    setOpen(false);
    setQuery("");
    if (id !== current) onChange(id);
  };

  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (!next) setQuery("");
        pick(0);
      }}
    >
      <PopoverTrigger
        type="button"
        disabled={disabled}
        aria-label={t("Code language: {label}", { label })}
        title={t("Code language")}
        className="composer-code-language inline-flex h-6 max-w-48 items-center gap-1 rounded-md px-1.5 text-xs text-secondary hover:bg-hover hover:text-foreground aria-expanded:bg-selected"
      >
        <span className="min-w-0 truncate">{label}</span>
        <Icon name="chevron-down" className="size-3 shrink-0 opacity-60" />
      </PopoverTrigger>
      <PopoverContent side="top" align="end" className="flex w-56 flex-col gap-1 p-1.5">
        <SearchField
          label={t("Search languages")}
          hideLabel
          placeholder={t("Search languages")}
          autoFocus
          role="combobox"
          aria-expanded="true"
          aria-controls={listId}
          aria-activedescendant={items[active] ? `${listId}-${active}` : undefined}
          value={query}
          onValueChange={(value) => {
            setQuery(value);
            pick(0);
          }}
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return;
            if (event.key === "ArrowDown" || event.key === "ArrowUp") {
              if (!items.length) return;
              event.preventDefault();
              pick((active + (event.key === "ArrowDown" ? 1 : -1) + items.length) % items.length);
            } else if (event.key === "Enter") {
              const item = items[active];
              if (!item) return;
              event.preventDefault();
              choose(item.id);
            }
          }}
        />
        {items.length === 0 ? (
          <p className="px-2 py-1.5 text-xs text-secondary">{t("No matching languages.")}</p>
        ) : (
          <div
            id={listId}
            role="listbox"
            aria-label={t("Code languages")}
            className="relative max-h-56 overflow-y-auto overscroll-contain"
          >
            <RowLight />
            {items.map((entry, at) => (
              <div
                id={`${listId}-${at}`}
                key={entry.id || "plain"}
                role="option"
                aria-selected={at === active}
                data-highlighted={at === active ? "" : undefined}
                data-current={entry.id === current ? "" : undefined}
                className="composer-menu-row relative flex h-7 cursor-pointer items-center gap-2 rounded-md px-2 text-xs select-none"
                onMouseMove={() => {
                  if (at !== active) pick(at);
                }}
                onClick={() => choose(entry.id)}
              >
                <span className="min-w-0 flex-1 truncate">{entry.id ? entry.label : t(entry.label)}</span>
                {entry.id === current ? <Icon name="check" className="size-3.5 shrink-0" /> : null}
              </div>
            ))}
          </div>
        )}
      </PopoverContent>
    </Popover>
  );
}
