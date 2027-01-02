import type { ProjectEntry } from "./bindings";

/** The picker's last row: it opens the Add project dialog instead of a project. */
export const ADD_PROJECT = "add-project";

export const folderName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? "";

/** The project in view first, then the rest as the app lists them, or as `order` had them when the picker opened. */
export function pickerRows(
  projects: ProjectEntry[],
  { current, query, order }: { current: string | null; query: string; order: string[] },
): ProjectEntry[] {
  const place = (project: ProjectEntry) => {
    const kept = order.indexOf(project.path);
    if (kept >= 0) return kept;
    return project.path === current ? -1 : order.length;
  };
  const rows = projects.toSorted((a, b) => place(a) - place(b));
  const needle = query.trim().normalize("NFC").toLowerCase();
  if (needle) return rows.filter((project) => project.name.normalize("NFC").toLowerCase().includes(needle));
  return [...rows, { name: "", path: ADD_PROJECT, pinned: false }];
}
