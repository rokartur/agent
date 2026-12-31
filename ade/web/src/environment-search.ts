export type EnvironmentsSearch = { cwd?: string; pick?: boolean; move?: string };

export function environmentsSearch(search: Record<string, unknown>): EnvironmentsSearch {
  return {
    cwd: typeof search.cwd === "string" ? search.cwd : undefined,
    pick: Boolean(search.pick) || undefined,
    move: typeof search.move === "string" ? search.move : undefined,
  };
}
