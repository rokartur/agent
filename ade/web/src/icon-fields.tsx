// The choice of an icon, an emoji or a monogram and its color, for a project (project-icon-picker.tsx) and for a thread
// group (sidebar-group-dialogs.tsx). Adapted from T3 Code, apps/web/src/components/settings/ProjectIconPickerDialog.tsx
// at 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { EmojiPickerCategories, EmojiPickerGrid, EmojiPickerHeader, EmojiPickerRoot } from "@rokartur/ui/emoji-picker";
import { Input } from "@rokartur/ui/input";
import { SearchField } from "@rokartur/ui/search-field";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { cn } from "cn";
import { useState } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { groupGlyphs } from "./project-glyphs";
import { PROJECT_COLORS } from "./sidebar-model";
import { customColor } from "./sidebar-row";

export type IconMode = "icons" | "emoji" | "monogram";

export function IconFields({
  mode,
  glyph,
  color,
  letters,
  lettersValid = true,
  customColors = false,
  onMode,
  onGlyph,
  onColor,
  onEmoji,
  onLetters,
}: {
  mode: IconMode;
  /** The name of the picked glyph. */
  glyph: string | null;
  color: string | null;
  letters: string;
  lettersValid?: boolean;
  /** Offers a color outside the palette, and none at all by a second click. */
  customColors?: boolean;
  onMode: (mode: IconMode) => void;
  onGlyph: (name: string) => void;
  onColor: (color: string | null) => void;
  onEmoji: (emoji: string) => void;
  onLetters: (letters: string) => void;
}) {
  const t = useTranslation();
  return (
    <>
      <SegmentedControlRoot
        label={t("Icon type")}
        className="w-full"
        options={[
          { value: "icons", label: t("Icons") },
          { value: "emoji", label: t("Emoji") },
          { value: "monogram", label: t("Monogram") },
        ]}
        value={mode}
        onValueChange={(next) => onMode(next as IconMode)}
      >
        <SegmentedControlList className="w-full *:flex-1" />
      </SegmentedControlRoot>
      {mode !== "emoji" && <ColorDots color={color} custom={customColors} onChange={onColor} />}
      {mode === "icons" && <GlyphPicker glyph={glyph} color={color} onPick={onGlyph} />}
      {mode === "emoji" && (
        <div className="h-72">
          <EmojiPickerRoot
            label={t("Emoji")}
            className="h-full w-full border-0 bg-transparent shadow-none"
            onSelect={({ emoji }) => onEmoji(emoji)}
          >
            <EmojiPickerHeader />
            <EmojiPickerCategories />
            <EmojiPickerGrid />
          </EmojiPickerRoot>
        </div>
      )}
      {mode === "monogram" && (
        <Input
          label={t("Letters")}
          description={lettersValid ? t("One or two letters or numbers.") : undefined}
          error={lettersValid ? undefined : t("One or two letters or numbers.")}
          autoComplete="off"
          className="w-28"
          value={letters}
          onChange={(event) => onLetters(event.target.value)}
        />
      )}
    </>
  );
}

function ColorDots({
  color,
  custom,
  onChange,
}: {
  color: string | null;
  custom: boolean;
  onChange: (color: string | null) => void;
}) {
  const t = useTranslation();
  const own = customColor(color);
  return (
    <div>
      <div className="mb-1.5 text-xs font-medium text-muted">{t("Color")}</div>
      <div role="group" aria-label={t("Icon color")} className="flex flex-wrap">
        {PROJECT_COLORS.map((each) => (
          <button
            key={each}
            type="button"
            aria-pressed={color === each}
            aria-label={each}
            className="grid size-6 place-items-center rounded-full"
            onClick={() => onChange(custom && color === each ? null : each)}
          >
            <span data-color={each} className={cn("sb-color", color === each && "sb-color-on")} />
          </button>
        ))}
        {custom && (
          <label className="relative grid size-6 place-items-center rounded-full" title={t("Custom color")}>
            <span className={cn("sb-color", own ? "sb-color-on" : "sb-color-any")} style={own} />
            <input
              type="color"
              aria-label={t("Custom color")}
              className="absolute inset-0 size-full opacity-0"
              value={own && color ? color : "#3b82f6"}
              onChange={(event) => onChange(event.target.value)}
            />
          </label>
        )}
      </div>
    </div>
  );
}

function GlyphPicker({
  glyph,
  color,
  onPick,
}: {
  glyph: string | null;
  color: string | null;
  onPick: (name: string) => void;
}) {
  const t = useTranslation();
  const [query, setQuery] = useState("");
  const words = query.trim().toLowerCase();
  const sections = Object.entries(groupGlyphs)
    .map(([category, names]) => ({
      category,
      names: names.filter((name) => name.replaceAll("-", " ").includes(words)),
    }))
    .filter(({ names }) => names.length > 0);
  return (
    <div
      className="flex flex-col gap-3"
      onKeyDown={(event) => {
        // Enter in the search would save the dialog.
        if (event.key === "Enter" && event.target instanceof HTMLInputElement) event.preventDefault();
      }}
    >
      <SearchField
        label={t("Search icons")}
        hideLabel
        placeholder={t("Search icons")}
        value={query}
        onValueChange={setQuery}
      />
      <div className="flex h-64 flex-col gap-3 overflow-y-auto p-0.5">
        {sections.map(({ category, names }) => (
          <section key={category} aria-label={t(category)}>
            <div className="mb-1.5 text-xs font-medium text-muted">{t(category)}</div>
            <div className="grid grid-cols-[repeat(auto-fill,minmax(2.25rem,1fr))] gap-0.5">
              {names.map((name) => (
                <button
                  key={name}
                  type="button"
                  aria-label={name.replaceAll("-", " ")}
                  aria-pressed={glyph === name}
                  className="flex size-9 items-center justify-center rounded-md text-muted hover:bg-hover hover:text-foreground aria-pressed:bg-selected aria-pressed:text-foreground aria-pressed:ring-1 aria-pressed:ring-border aria-pressed:ring-inset"
                  onClick={() => onPick(name)}
                >
                  <span
                    data-color={(glyph === name && color) || undefined}
                    style={glyph === name ? customColor(color) : undefined}
                    className={cn("inline-flex", glyph === name && color && "text-(--sb-color)")}
                  >
                    <Icon name={name} className="size-4.5" />
                  </span>
                </button>
              ))}
            </div>
          </section>
        ))}
        {!sections.length && <p className="py-10 text-center text-muted">{t("No icons found.")}</p>}
      </div>
    </div>
  );
}
