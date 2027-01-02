/** One branch as the picker lists it: here, on a remote, or both. */
export type RefChoice = { label: string; local?: string; remote?: string };

/** Git lists `main` and `origin/main` apart; they are one row, which follows the order of the first of them. */
export function refChoices(refs: readonly string[]): RefChoice[] {
  const names = new Set(refs);
  const parts = (ref: string) => {
    const slash = ref.indexOf("/");
    return { remote: ref.slice(0, slash), rest: ref.slice(slash + 1) };
  };
  const remotes = new Set(["origin"]);
  for (const ref of refs) if (ref.includes("/") && names.has(parts(ref).rest)) remotes.add(parts(ref).remote);
  const choices = new Map<string, RefChoice>();
  const choice = (label: string) => {
    if (!choices.has(label)) choices.set(label, { label });
    return choices.get(label)!;
  };
  for (const ref of refs) {
    const { remote, rest } = parts(ref);
    if (!remotes.has(remote)) choice(ref).local = ref;
    // Two remotes with one branch name: the second keeps its full name.
    else if (choices.get(rest)?.remote) choice(ref).remote = ref;
    else choice(rest).remote = ref;
  }
  return [...choices.values()];
}

const COMMIT_PATH: Record<string, string> = { gitlab: "/-/commit/", bitbucket: "/commits/" };

export function commitUrl(
  repo:
    | { provider: string | null; remote: { host: string; owner: string; name: string } | null; page?: string }
    | undefined,
  sha: string,
) {
  if (!repo?.provider || !repo.remote) return;
  if (repo.page) return `${repo.page}/commits/${sha}`;
  const { host, owner, name } = repo.remote;
  if (repo.provider === "azure-devops") return `https://${host}/${owner}/_git/${name}/commit/${sha}`;
  return `https://${host}/${owner}/${name}${COMMIT_PATH[repo.provider] ?? "/commit/"}${sha}`;
}
