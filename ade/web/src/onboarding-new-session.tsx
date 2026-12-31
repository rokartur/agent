// New session without a project in view (WIN-27), after T3 Code's "New thread in…" palette: the projects, with No
// project among them, and a search. Picking one hands its folder to the caller; Escape or closing creates nothing.
import {
  CommandPaletteHeader,
  CommandPaletteList,
  CommandPaletteRoot,
  type CommandItem,
} from "@rokartur/ui/command-palette";
import { Dialog, DialogPopup, DialogTitle } from "@rokartur/ui/dialog";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "./internationalization";
import { projects } from "./ipc";
import { onboardingError } from "./onboarding-ipc";
import { newSessionEntries } from "./onboarding-model";

const LOADING_ID = "new-session:loading";
const FAILED_ID = "new-session:failed";

/**
 * The menu. `onPick` gets the folder to start in, "" for No project; the menu leaves closing to the caller, which
 * sets `open` to false. `onClose` runs on Escape and on a click outside.
 */
export function NewSessionProjectMenu({
  open,
  onPick,
  onClose,
}: {
  readonly open: boolean;
  readonly onPick: (path: string) => void;
  readonly onClose: () => void;
}) {
  const t = useTranslation();
  const list = useQuery({ queryKey: ["projects"], queryFn: projects, enabled: open });
  const entries = newSessionEntries(list.data ?? []);
  const status: CommandItem[] = list.isPending
    ? [{ id: LOADING_ID, label: t("Reading projects…"), pinned: true }]
    : list.isError
      ? [
          {
            id: FAILED_ID,
            label: "Could not read projects",
            description: `${onboardingError(list.error)} Choose to try again.`,
            pinned: true,
          },
        ]
      : [];
  const items: CommandItem[] = [
    ...status,
    ...entries.map((entry) => ({
      id: entry.id,
      label: entry.label,
      description: entry.description,
      keywords: [...entry.keywords],
      group: "Projects",
    })),
  ];
  const pick = (item: CommandItem) => {
    if (item.id === LOADING_ID) return;
    if (item.id === FAILED_ID) {
      void list.refetch();
      return;
    }
    const entry = entries.find((candidate) => candidate.id === item.id);
    if (entry) onPick(entry.path);
  };
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogPopup className="w-[36rem] max-w-[90vw] p-0">
        <DialogTitle className="sr-only">New session in…</DialogTitle>
        {open ? (
          <CommandPaletteRoot autoFocus items={items} onClose={onClose} onSelect={pick}>
            <CommandPaletteHeader placeholder="Search projects" />
            <CommandPaletteList />
          </CommandPaletteRoot>
        ) : null}
      </DialogPopup>
    </Dialog>
  );
}
