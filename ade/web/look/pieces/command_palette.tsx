import {
  CommandPaletteEmpty,
  CommandPaletteHeader,
  CommandPaletteItem,
  CommandPaletteList,
  CommandPaletteRoot,
  useCommandPalette,
  type CommandItem,
} from "@rokartur/ui/command-palette";
import type { ReactNode } from "react";
import { PaletteResults } from "../../src/palette-results";

const actions = [
  { id: "new", group: "Session actions", label: "New session", shortcut: "⌘N" },
  { id: "fork", group: "Session actions", label: "Fork session", reason: "Open a session first." },
  { id: "agent", group: "Projects", label: "agent", description: "/Users/me/Developer/agent", submenu: [] },
  { id: "icons", group: "Projects", label: "icons", description: "/Users/me/Developer/icons", keywords: ["svg"] },
  { id: "settings", group: "Settings", label: "Appearance" },
  ...Array.from({ length: 8 }, (_, index) => ({ id: `theme-${index}`, group: "Themes", label: `Theme ${index + 1} (dark)` })),
] as CommandItem[];
const sessions = ["Fix the sidebar", "Port the palette", "Release notes"].map((label, index) => ({
  id: `${index}`,
  label,
  description: `Working · agent / claude ${index}`,
}));
const lines = [
  { id: "a", label: "src/main.rs:12", description: "    ui::kit::install(cx);" },
  { id: "b", label: "src/ui/mod.rs:3", description: "pub mod kit; // the Kit of controls" },
];

const Column = ({ children }: { children: ReactNode }) => (
  <div style={{ width: 576, display: "flex", flexDirection: "column", gap: 24 }}>{children}</div>
);
const none = () => {};

/** `FileResults` of palette.tsx, which keeps it to itself. */
function Lines() {
  const { filtered, query, listRef } = useCommandPalette().state;
  const needle = query.trim().toLowerCase();
  return (
    <div ref={listRef} role="listbox" className="max-h-[min(342px,54dvh)] overflow-auto px-2 py-1.5">
      {!filtered.length && <CommandPaletteEmpty />}
      {filtered.map((item, index) => {
        const text = item.description ?? "";
        const start = text.toLowerCase().indexOf(needle);
        const end = start + needle.length;
        return (
          <CommandPaletteItem key={item.id} item={item} index={index}>
            <span className="truncate">{item.label}</span>
            <span className="min-w-0 flex-1 truncate text-sm text-secondary">
              {start < 0 || !needle ? text : <>{text.slice(0, start)}<mark>{text.slice(start, end)}</mark>{text.slice(end)}</>}
            </span>
          </CommandPaletteItem>
        );
      })}
    </div>
  );
}

export default () => (
  <div className="text-sm" style={{ display: "flex", gap: 24, padding: 24 }}>
    <Column>
      <CommandPaletteRoot items={actions} onClose={none}>
        <CommandPaletteHeader className="palette-header" placeholder="Run a command..." />
        <PaletteResults queryChanged={none} back={none} warning />
      </CommandPaletteRoot>
    </Column>
    <Column>
      <CommandPaletteRoot items={sessions} onClose={none}>
        <CommandPaletteHeader className="palette-header" placeholder="Jump to a session..." />
        <CommandPaletteList />
      </CommandPaletteRoot>
      <CommandPaletteRoot items={lines} onClose={none}>
        <CommandPaletteHeader className="palette-header" placeholder="Search the files..." />
        <Lines />
      </CommandPaletteRoot>
    </Column>
  </div>
);
