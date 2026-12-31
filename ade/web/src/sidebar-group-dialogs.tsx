// Thread groups (BAR-58, BAR-59): the picker that adds threads to a group or makes one, and the editor of its look.
import { Button } from "@rokartur/ui/button";
import {
  CommandPaletteClear,
  CommandPaletteHeader,
  CommandPaletteInput,
  CommandPaletteList,
  CommandPaletteRoot,
  CommandPaletteSearchIcon,
  useCommandPalette,
  type CommandItem,
} from "@rokartur/ui/command-palette";
import { Dialog, DialogPopup, DialogTitle } from "@rokartur/ui/dialog";
import { EmojiPickerCategories, EmojiPickerGrid, EmojiPickerHeader, EmojiPickerRoot } from "@rokartur/ui/emoji-picker";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { SearchField } from "@rokartur/ui/search-field";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { cn } from "cn";
import { useEffect, useState } from "react";
import { Icon } from "./icon";
import { useTranslation, interpolate, type Translate } from "./internationalization";
import { groupGlyphs } from "./project-glyphs";
import { PROJECT_COLORS, type ThreadGroup } from "./sidebar-model";
import { customColor, GroupMark } from "./sidebar-row";

export type GroupRequest = { kind: "add"; ids: string[] } | { kind: "edit"; group: ThreadGroup };

const NEW_GROUP = "group:new";
const threads = (count: number) => `${count} ${count === 1 ? "thread" : "threads"}`;

export function groupChoices(
  groups: ThreadGroup[],
  titlesOf: (group: string) => string[],
  query: string,
  t: Translate = interpolate,
) {
  const items: CommandItem[] = groups.map((group) => {
    const titles = titlesOf(group.id);
    return {
      id: group.id,
      label: group.name,
      description: [threads(titles.length), ...titles.slice(0, 1)].join(" · "),
      icon: <GroupMark icon={group.icon} color={group.color} />,
      group: t("Groups"),
    };
  });
  const name = query.trim();
  if (name && !groups.some((group) => group.name.toLowerCase() === name.toLowerCase()))
    items.push({
      id: NEW_GROUP,
      label: t("Create group “{name}”", { name }),
      icon: <Icon name="plus" className="size-4" />,
      group: t("New"),
      pinned: true,
    });
  return items;
}

/** Hands the palette's own query to the dialog, which offers a group of that name. */
function QueryReader({ onQuery }: { onQuery: (query: string) => void }) {
  const { query } = useCommandPalette().state;
  useEffect(() => onQuery(query), [query, onQuery]);
  return null;
}

export function GroupPicker({
  title,
  groups,
  titlesOf,
  onPick,
  onClose,
}: {
  title: string;
  groups: ThreadGroup[];
  /** The titles of a group's threads. */
  titlesOf: (group: string) => string[];
  onPick: (group: ThreadGroup) => void;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [query, setQuery] = useState("");
  const pick = (item: CommandItem) => {
    const known = groups.find((group) => group.id === item.id);
    onPick(known ?? { id: crypto.randomUUID(), name: query.trim(), icon: null, color: null, collapsed: false });
  };
  return (
    <Dialog open onOpenChange={(next) => !next && onClose()}>
      <DialogPopup className="p-0">
        <DialogTitle className="sr-only">{title}</DialogTitle>
        <CommandPaletteRoot
          autoFocus
          items={groupChoices(groups, titlesOf, query, t)}
          onClose={onClose}
          onSelect={pick}
          className="border-0 bg-transparent shadow-none"
        >
          <QueryReader onQuery={setQuery} />
          <CommandPaletteHeader className="palette-header">
            <CommandPaletteSearchIcon />
            <CommandPaletteInput label={t("Group name")} placeholder={t("Find or create a group…")} />
            <CommandPaletteClear />
          </CommandPaletteHeader>
          <CommandPaletteList
            empty={<p className="px-2 py-4 text-center text-muted">{t("Type a name to create the first group.")}</p>}
          />
        </CommandPaletteRoot>
      </DialogPopup>
    </Dialog>
  );
}

type Tab = "icons" | "emoji" | "monogram";
type Category = keyof typeof groupGlyphs;
const CATEGORIES = Object.keys(groupGlyphs) as Category[];

function tabOf(icon: string | null): Tab {
  if (!icon || icon.startsWith("iconly:")) return "icons";
  return /^[\p{L}\p{N}]+$/u.test(icon) ? "monogram" : "emoji";
}

export function GroupEditor({
  group,
  count,
  onSave,
  onClose,
}: {
  group: ThreadGroup;
  /** How many threads it has. */
  count: number;
  onSave: (group: ThreadGroup) => void;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [name, setName] = useState(group.name);
  const [icon, setIcon] = useState(group.icon);
  const [color, setColor] = useState(group.color);
  const [tab, setTab] = useState(() => tabOf(group.icon));
  const [unnamed, setUnnamed] = useState(false);
  return (
    <Dialog open onOpenChange={(next) => !next && onClose()}>
      <DialogPopup className="w-[min(100%-2rem,35rem)]">
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (!name.trim()) return setUnnamed(true);
            onSave({ ...group, name: name.trim(), icon: icon?.trim() || null, color });
          }}
        >
          <div className="flex items-center gap-3 p-4">
            <span className="grid size-10 flex-none place-items-center rounded-control bg-surface-muted">
              <GroupMark icon={icon} color={color} className="text-lg" />
            </span>
            <div className="min-w-0 flex-1">
              <DialogTitle className="text-xs font-normal text-muted">{`Edit group · ${threads(count)}`}</DialogTitle>
              <input
                aria-label={t("Group name")}
                aria-invalid={unnamed || undefined}
                placeholder={t("Group name")}
                className="mt-1 w-full border-0 bg-transparent text-base font-medium"
                value={name}
                onChange={(event) => {
                  setName(event.target.value);
                  setUnnamed(false);
                }}
              />
              {unnamed && (
                <p role="alert" className="sb-error">
                  {t("Name the group.")}
                </p>
              )}
            </div>
            <ColorMenu color={color} onChange={setColor} />
          </div>
          <div className="px-4 pb-3">
            <SegmentedControlRoot
              label={t("Icon type")}
              options={[
                { value: "icons", label: "Icons" },
                { value: "emoji", label: "Emoji" },
                { value: "monogram", label: "Monogram" },
              ]}
              value={tab}
              onValueChange={(next) => setTab(next as Tab)}
            >
              <SegmentedControlList />
            </SegmentedControlRoot>
          </div>
          <div className="h-80 border-y border-border-subtle">
            {tab === "icons" && <GlyphPicker icon={icon} onPick={setIcon} />}
            {tab === "emoji" && (
              <EmojiPickerRoot
                label="Group emoji"
                className="h-full w-full border-0 bg-transparent shadow-none"
                onSelect={({ emoji }) => setIcon(emoji)}
              >
                <EmojiPickerHeader />
                <EmojiPickerCategories />
                <EmojiPickerGrid />
              </EmojiPickerRoot>
            )}
            {tab === "monogram" && (
              <div className="p-4">
                <input
                  aria-label="Group monogram"
                  placeholder={t("Up to two letters")}
                  className="sb-input"
                  value={tabOf(icon) === "monogram" ? (icon ?? "") : ""}
                  onChange={(event) =>
                    setIcon([...event.target.value.replace(/[^\p{L}\p{N}]/gu, "")].slice(0, 2).join("") || null)
                  }
                />
              </div>
            )}
          </div>
          <div className="flex items-center gap-2 p-3">
            <Button type="button" variant="ghost" disabled={!icon} onClick={() => setIcon(null)}>
              {t("Remove icon")}
            </Button>
            <span className="flex-1" />
            <Button type="button" variant="ghost" onClick={onClose}>
              {t("Cancel")}
            </Button>
            <Button type="submit">{t("Save")}</Button>
          </div>
        </form>
      </DialogPopup>
    </Dialog>
  );
}

function ColorMenu({ color, onChange }: { color: string | null; onChange: (color: string | null) => void }) {
  const t = useTranslation();
  return (
    <Popover>
      <PopoverTrigger
        type="button"
        aria-label={t("Group color: {named}", { named: color ?? "none" })}
        className="flex items-center gap-2 rounded-control border border-border px-2.5 py-1.5 text-sm capitalize"
      >
        <span className="sb-color size-3" data-color={color ?? undefined} style={customColor(color)} />
        {customColor(color) ? color?.toUpperCase() : (color ?? t("No color"))}
        <Icon name="chevron-down" className="size-3.5" />
      </PopoverTrigger>
      <PopoverContent align="end" className="grid gap-3">
        <div role="radiogroup" aria-label={t("Group color")} className="grid grid-cols-9 gap-2">
          {PROJECT_COLORS.map((each) => (
            <button
              key={each}
              type="button"
              role="radio"
              aria-checked={color === each}
              aria-label={each}
              data-color={each}
              className={cn("sb-color", color === each && "sb-color-on")}
              onClick={() => onChange(color === each ? null : each)}
            />
          ))}
        </div>
        <label className="flex items-center justify-between gap-2 text-muted">
          {t("Custom color")}
          <input
            type="color"
            value={customColor(color) && color ? color : "#3b82f6"}
            onChange={(event) => onChange(event.target.value)}
          />
        </label>
      </PopoverContent>
    </Popover>
  );
}

function GlyphPicker({ icon, onPick }: { icon: string | null; onPick: (icon: string) => void }) {
  const t = useTranslation();
  const [category, setCategory] = useState<Category | null>(null);
  const [query, setQuery] = useState("");
  const words = query.trim().toLowerCase();
  const all = Object.values(groupGlyphs).flat();
  const listed = words
    ? all.filter((name) => name.replaceAll("-", " ").includes(words))
    : category
      ? groupGlyphs[category]
      : all;
  return (
    <div className="flex h-full">
      <div role="group" aria-label="Icon category" className="flex w-28 flex-none flex-col gap-0.5 p-2">
        {[null, ...CATEGORIES].map((each) => (
          <button
            key={each ?? "All"}
            type="button"
            aria-pressed={!words && category === each}
            className="rounded-control px-2 py-1.5 text-start text-muted hover:text-foreground aria-pressed:bg-surface-muted aria-pressed:text-foreground"
            onClick={() => {
              setCategory(each);
              setQuery("");
            }}
          >
            {each ?? t("All")}
          </button>
        ))}
      </div>
      <div className="flex min-w-0 flex-1 flex-col gap-2 border-s border-border-subtle p-2">
        <SearchField
          label={t("Search icons")}
          hideLabel
          placeholder={t("Search icons")}
          value={query}
          onValueChange={setQuery}
        />
        <div className="grid flex-1 auto-rows-min grid-cols-[repeat(auto-fill,2.25rem)] overflow-y-auto">
          {listed.map((name) => (
            <button
              key={name}
              type="button"
              aria-label={`Use ${name} icon`}
              aria-pressed={icon === "iconly:" + name}
              className="grid size-9 place-items-center rounded-control text-muted hover:bg-surface-muted hover:text-foreground aria-pressed:bg-surface-muted aria-pressed:text-foreground"
              onClick={() => onPick("iconly:" + name)}
            >
              <Icon name={name} className="size-4.5" />
            </button>
          ))}
          {!listed.length && <p className="col-span-full p-4 text-center text-muted">No icon has that name.</p>}
        </div>
      </div>
    </div>
  );
}
