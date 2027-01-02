// Thread groups (BAR-58, BAR-59), after T3 Code's `ThreadGroupDialog.tsx` and `ThreadGroupIconEditor.tsx`: the dialog
// that adds threads to a group or makes one, and the editor of its look.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogDescription, DialogHeader, DialogPopup, DialogTitle } from "@rokartur/ui/dialog";
import { useState, type ReactNode } from "react";
import { DialogFooter } from "./dialog-footer";
import { Icon } from "./icon";
import { IconFields, type IconMode } from "./icon-fields";
import { useTranslation } from "./internationalization";
import type { ThreadGroup } from "./sidebar-model";
import { GroupMark } from "./sidebar-row";

export type GroupRequest = { kind: "add"; ids: string[] } | { kind: "edit"; group: ThreadGroup };

const NAME_LENGTH = 80;

function Heading({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <DialogHeader>
      <div className="flex items-center gap-2">
        <Icon name="list-tree" className="size-4" />
        <DialogTitle>{title}</DialogTitle>
      </div>
      {children}
    </DialogHeader>
  );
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
  const name = query.trim();
  const typed = name.toLowerCase();
  const named = groups.find((group) => group.name.toLowerCase() === typed);
  const matching = groups.filter((group) => group.name.toLowerCase().includes(typed));
  return (
    <Dialog open onOpenChange={(next) => !next && onClose()}>
      <DialogPopup className="w-[min(100%-2rem,28rem)]">
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (name) onPick(named ?? { id: crypto.randomUUID(), name, icon: null, color: null, collapsed: false });
          }}
        >
          <Heading title={title} />
          <DialogBody>
            <input
              autoFocus
              aria-label={t("Group name")}
              placeholder={t("Group name")}
              maxLength={NAME_LENGTH}
              className="sb-input w-full"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
            />
            {matching.length > 0 && (
              <div className="mt-3 flex max-h-72 flex-col overflow-y-auto">
                {matching.map((group) => (
                  <button
                    key={group.id}
                    type="button"
                    className="flex h-9 flex-none items-center gap-2 rounded-md px-2 text-start text-sm hover:bg-hover"
                    onClick={() => onPick(group)}
                  >
                    <GroupMark icon={group.icon} color={group.color} />
                    <span className="truncate" dir="auto">
                      {group.name}
                    </span>
                    <span className="min-w-0 flex-1 truncate text-end text-xs text-muted" dir="auto">
                      {titlesOf(group.id)[0]}
                    </span>
                  </button>
                ))}
              </div>
            )}
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={onClose}>
                {t("Cancel")}
              </Button>
              <Button type="submit" disabled={!name}>
                {named ? t("Add to group") : t("Create group")}
              </Button>
            </DialogFooter>
          </DialogBody>
        </form>
      </DialogPopup>
    </Dialog>
  );
}

function modeOf(icon: string | null): IconMode {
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
  const [mode, setMode] = useState(() => modeOf(group.icon));
  return (
    <Dialog open onOpenChange={(next) => !next && onClose()}>
      <DialogPopup className="w-[min(100%-2rem,34rem)]">
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (name.trim()) onSave({ ...group, name: name.trim(), icon: icon?.trim() || null, color });
          }}
        >
          <Heading title={t("Edit group")}>
            <DialogDescription>{t("Change the group's name, icon, and color.")}</DialogDescription>
          </Heading>
          <DialogBody>
            <div className="flex flex-col gap-4">
              <label className="flex flex-col gap-1.5 font-medium">
                {t("Name")}
                <input
                  autoFocus
                  autoComplete="off"
                  aria-invalid={!name.trim() || undefined}
                  maxLength={NAME_LENGTH}
                  className="sb-input font-normal"
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                />
              </label>
              <Preview
                name={name.trim() || group.name}
                {...{ icon, color, count }}
                remove={icon ? () => setIcon(null) : undefined}
              />
              <IconFields
                mode={mode}
                glyph={modeOf(icon) === "icons" && icon ? icon.slice("iconly:".length) : null}
                color={color}
                letters={modeOf(icon) === "monogram" && icon ? icon : ""}
                customColors
                onMode={setMode}
                onGlyph={(name) => setIcon("iconly:" + name)}
                onColor={setColor}
                onEmoji={setIcon}
                onLetters={(letters) =>
                  setIcon([...letters.replace(/[^\p{L}\p{N}]/gu, "")].slice(0, 2).join("") || null)
                }
              />
            </div>
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={onClose}>
                {t("Cancel")}
              </Button>
              <Button type="submit" disabled={!name.trim()}>
                {t("Save")}
              </Button>
            </DialogFooter>
          </DialogBody>
        </form>
      </DialogPopup>
    </Dialog>
  );
}

function Preview({
  name,
  icon,
  color,
  count,
  remove,
}: Pick<ThreadGroup, "name" | "icon" | "color"> & { count: number; remove?: () => void }) {
  const t = useTranslation();
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex h-6 items-center justify-between font-medium">
        {t("Preview")}
        {remove && (
          <button
            type="button"
            className="h-6 rounded-md px-2 text-xs font-medium text-danger hover:bg-danger/8"
            onClick={remove}
          >
            {t("Remove icon")}
          </button>
        )}
      </div>
      <div aria-hidden className="flex h-9 items-center gap-2 rounded-control border border-border/60 px-2 font-medium">
        <GroupMark icon={icon} color={color} />
        <span className="min-w-0 flex-1 truncate" dir="auto">
          {name}
        </span>
        <span className="text-xs font-normal text-muted tabular-nums">{count}</span>
      </div>
    </div>
  );
}
