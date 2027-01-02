import { CommandPaletteRoot, type CommandItem } from "@rokartur/ui/command-palette";
import { Dialog, DialogPopup, DialogTitle } from "@rokartur/ui/dialog";
import { useState } from "react";

import { useTranslation } from "./internationalization";
import { projectRows, searchEntries, type Entry } from "./palette-model";
import { PaletteFooter, PaletteHeader, PaletteKeys, PaletteResults } from "./palette-results";
import { sameFolder } from "./project-path";

export type MoveRequest = {
  id: string;
  /** The project the thread is in. */
  from: string;
  /** The project it was dropped on, which leads the list. */
  to: string | null;
  /** It is in no project. */
  scratch: boolean;
  /** It works in a checkout of its own, so its project's folder is a place to move to. */
  worktree: boolean;
};

export type Target = { name: string; path: string; pinned: boolean; icon?: string };

const ROW = "move-to:";
const pathOf = (id: string) => id.slice(ROW.length);

/** The folders a thread can move to, as rows: the one it was dropped on first, then its own project. */
export function moveTargets(
  request: MoveRequest,
  projects: Target[],
  t: (text: string) => string,
  onPin: (path: string, pinned: boolean) => void,
): Entry[] {
  const current = (path: string) => sameFolder(path, request.from);
  const rows = projects
    .filter(({ path }) => request.worktree || !current(path))
    .toSorted((a, b) => Number(current(b.path)) - Number(current(a.path)))
    .map(({ name, path, pinned, icon }): Entry => ({
      id: ROW + path,
      group: "Projects",
      label: name,
      description: [current(path) && t("Current"), path].filter(Boolean).join(" · "),
      below: true,
      mark: { label: name, icon },
      pin: { pinned, toggle: () => onPin(path, !pinned) },
    }));
  const noProject: Entry = {
    id: ROW,
    group: "Projects",
    label: t("No project"),
    icon: "message-square-dashed",
    keywords: ["without project", "none", "chat"],
  };
  const all = request.scratch ? rows : projectRows(rows, noProject);
  const dropped = ({ id }: Entry) => request.to !== null && sameFolder(pathOf(id), request.to);
  return all.toSorted((a, b) => Number(dropped(b)) - Number(dropped(a)));
}

export function ThreadProjectPicker({
  request,
  projects,
  onPin,
  onMove,
  onClose,
}: {
  request: MoveRequest;
  projects: Target[];
  onPin: (path: string, pinned: boolean) => void;
  /** An empty `project` is No project. */
  onMove: (id: string, project: string, name: string) => void;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [query, setQuery] = useState("");
  // Found here, so the kit's own filter keeps them all.
  const entries = searchEntries(moveTargets(request, projects, t, onPin), query).map((entry) => ({
    ...entry,
    pinned: true,
  }));
  const label = t("Move to project…");
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup
        className="palette-popup"
        initialFocus={() => document.querySelector<HTMLElement>(".palette-popup input")}
      >
        <DialogTitle className="sr-only">{label}</DialogTitle>
        <CommandPaletteRoot
          className="palette"
          autoFocus
          items={entries.map((entry) => ({ ...entry, group: entry.id })) as CommandItem[]}
          onClose={onClose}
          onSelect={({ id, label: name }) => onMove(request.id, pathOf(id), name)}
        >
          <PaletteHeader placeholder={label} />
          <PaletteKeys onQuery={setQuery} restored={EMPTY} close={onClose} copy={ignore} />
          <PaletteResults entries={entries} empty={t("No matching projects.")} query={query} jumpKeys={noKeys} />
          <PaletteFooter
            enter={t("Move")}
            backspace={false}
            copyKeys={NONE}
            status={t("Files don't move")}
            close={onClose}
          />
        </CommandPaletteRoot>
      </DialogPopup>
    </Dialog>
  );
}

const EMPTY = { query: "" };
const NONE: string[] = [];
const ignore = () => {};
const noKeys = () => undefined;
