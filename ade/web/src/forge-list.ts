// The rows of the pull requests and issues page: which repositories it reads, one read for each, and how the reads make
// one list. A read is kept for a minute, so a filter, an order or another visit asks no host again, and few tools run
// at a time: the hosts count the calls of a list of every project.
import { useQueries, useQueryClient } from "@tanstack/react-query";
import { forgeQuery, forgeRepo, type ForgeKind, type ForgeRepo, type ForgeScope } from "./forge-ipc";
import { hostQuery, needsGithub, PAGE, takingTurns, type Filters, type Listed } from "./forge-list-model";

/** Where rows can be read: a project's folder, or a session whose files are elsewhere. */
export type Source = {
  id: string;
  dir: string;
  name: string;
  scope: ForgeScope;
  /** The session an item is worked on through: it alone can link, watch and be handed a task. */
  owner?: string;
};
export type Place = Source & { repo: ForgeRepo; slug: string };

const FRESH = 60_000;
const inTurn = takingTurns(4);

/** The repositories behind `sources`, each once, however many folders hold a copy of it. */
export function usePlaces(sources: Source[]) {
  const repos = useQueries({
    queries: sources.map(({ id, scope }) => ({
      queryKey: ["forge-repo", id],
      queryFn: () => forgeRepo(scope),
      staleTime: FRESH,
    })),
  });
  const places = new Map<string, Place>();
  sources.forEach((source, at) => {
    const repo = repos[at]!.data;
    if (!repo?.provider || !repo.remote) return;
    const { host, owner, name } = repo.remote;
    const slug = `${owner}/${name}`;
    const key = `${host}/${slug}`.toLowerCase();
    // A copy with a session wins: an item can then be linked, watched and handed to an agent.
    if (places.get(key)?.owner || (places.has(key) && !source.owner)) return;
    places.set(key, { ...source, repo, slug });
  });
  const first = repos[0];
  return {
    places: [...places.values()],
    /** Why the only repository a thread has cannot be listed. */
    reason: first?.isError ? String(first.error) : (first?.data?.blocked ?? ""),
    pending: repos.some((repo) => repo.isPending),
  };
}

export function useForgeList(kind: ForgeKind, places: Place[], filters: Filters, asked: string, limit: number) {
  const client = useQueryClient();
  const read = places.filter(
    (place) => !place.repo.blocked && (!needsGithub(filters) || place.repo.provider === "github"),
  );
  const queries = read.map((place) => {
    const key = (most: number) => ["forge", place.id, kind, hostQuery(filters, asked, most)];
    return {
      queryKey: key(limit),
      queryFn: () => inTurn(() => forgeQuery(place.scope, kind, hostQuery(filters, asked, limit))),
      staleTime: FRESH,
      retry: false,
      // The rows so far stay in sight while more are read.
      placeholderData: () => client.getQueryData<Awaited<ReturnType<typeof forgeQuery>>>(key(limit - PAGE)),
    };
  });
  const lists = useQueries({ queries });
  const rows = lists.flatMap((list, at): Listed[] => {
    const { id, slug, scope } = read[at]!;
    return (list.data ?? []).map((row) => ({
      ...row,
      key: `${id}#${row.number}`,
      place: id,
      scope,
      repository: slug,
    }));
  });
  return {
    rows,
    failed: lists.flatMap((list, at) => (list.isError ? [{ place: read[at]!, error: String(list.error) }] : [])),
    pending: lists.some((list) => list.isPending),
    fetching: lists.some((list) => list.isFetching),
    /** The most rows one repository gave: at the limit there may be more. */
    fullest: Math.max(0, ...lists.map((list) => list.data?.length ?? 0)),
    refresh: () => Promise.all(lists.map((list) => list.refetch())),
  };
}
