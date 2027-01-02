/** An archived thread as Settings lists it: its times come with the sidebar's own state, which may still be read. */
export interface ArchivedThread {
  id: string;
  title: string;
  cwd: string;
  project: string;
  project_label: string;
  updated?: number;
  created?: number;
  /** Not known of a thread archived before the store kept it. */
  archived?: number;
}

export interface ArchiveGroup {
  project: string;
  label: string;
  threads: ArchivedThread[];
}

const fold = (text: string) =>
  text
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();

const archivedAt = (thread: ArchivedThread) => thread.archived ?? thread.updated ?? 0;

/** The threads by project, the last archived first, of `project` alone when one is picked and of those `query` finds. */
export function archiveGroups(
  threads: readonly ArchivedThread[],
  project: string | null,
  query: string,
): ArchiveGroup[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  const groups = new Map<string, ArchiveGroup>();
  for (const thread of threads) {
    if (project !== null && thread.project !== project) continue;
    const text = fold(`${thread.title} ${thread.project_label} ${thread.cwd}`);
    if (!words.every((word) => text.includes(word))) continue;
    const group = groups.get(thread.project);
    if (group) group.threads.push(thread);
    else groups.set(thread.project, { project: thread.project, label: thread.project_label, threads: [thread] });
  }
  for (const group of groups.values()) group.threads.sort((a, b) => archivedAt(b) - archivedAt(a));
  return [...groups.values()];
}
