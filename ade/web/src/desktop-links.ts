// What a link opens (an `agent://` one, or a web page when Agent is the default browser), after T3 Code's `apps/web/src/components/promptLinks/NewThreadLinkView.tsx`,
// `ThreadLinkPrompt.tsx` and `apps/web/src/components/desktop/DesktopWebLinkCoordinator.tsx` at 3f4e5a2. A link only
// ever opens a session and fills its draft: nothing here sends, picks a permission mode or switches a branch.
//
// The decisions are plain functions over what the window knows (its sessions, its projects and their remotes), so the
// tests drive them without a window. `desktop-shell.tsx` carries them out.

import {
  pairingCode,
  pairingOrigin,
  parseAppLink,
  parseNewThreadLink,
  parseThreadLinkPrompt,
  promptLinkRepositoryName,
  type LinkedPrompt,
  type NewThreadLink,
  type PromptLinkPullRequest,
  type PromptLinkRepository,
} from "./desktop-prompt-link";
import { repositoryPath } from "./forge-data-center-model";
import { msg, translate } from "./internationalization";
import { addressProblem, looksLikeCode } from "./linked-hosts-model";

/** T3 Code's titles for a link that opened nothing. */
export const LINK_FAILED = msg("Could not open the link");
export const PROMPT_FAILED = msg("Could not open the linked prompt");

export const MALFORMED_LINK = msg(
  "This is not a link Agent can open. Nothing was changed: your draft and the open thread are as they were.",
);

/** A session of the window, as far as a link needs it. */
export type LinkSession = { id: string; project: string };
export type LinkProject = { name: string; path: string };
export type LinkRemote = { host: string; owner: string; name: string };

/** What the window knows, asked only when a link needs it. */
export type LinkWorld = {
  sessions: readonly LinkSession[];
  /** The project of the session in front, tried first when several projects share a repository. */
  currentProject: string | null;
  projects: () => Promise<readonly LinkProject[]>;
  /** The repository a project's checkout pushes to; null without one. */
  remoteOf: (project: string) => Promise<LinkRemote | null>;
  /** The pull requests linked to a session. */
  pullRequestsOf: (session: string) => Promise<readonly { number: number }[]>;
};

/** A link, read. `problem` is said to the person, its title and message being messages of the catalogs; the link opened
 * nothing. */
export type ReadLink =
  | { kind: "problem"; title: string; message: string }
  | { kind: "new"; link: NewThreadLink }
  | { kind: "thread"; session: string; prompt: LinkedPrompt | null; promptProblem: string | null }
  | { kind: "pair"; url: string }
  | WebLink;

/** A web page, or a file by its `file:` URL, which the OS handed to its default browser. */
export type WebLink = { kind: "web"; url: string; pullRequest: WebPullRequest | null };
export type WebPullRequest = { repository: Pick<PromptLinkRepository, "host" | "path">; number: number };

// Any host is read: only a connected project's remote can match it. Azure's `_git` is not part of a remote's path.
const PULL_REQUEST_PAGE = /^\/(.+?)\/(?:pulls?|-\/merge_requests|pull-requests|pullrequest)\/(\d+)(?:\/|$)/;

function readWebLink(raw: string): WebLink | null {
  const url = URL.canParse(raw) ? new URL(raw) : null;
  if (url?.protocol === "file:") return { kind: "web", url: raw, pullRequest: null };
  if (url?.protocol !== "http:" && url?.protocol !== "https:") return null;
  const [, path, number] = PULL_REQUEST_PAGE.exec(url.pathname) ?? [];
  const pullRequest = path
    ? {
        repository: { host: url.hostname.replace(/^www\./, ""), path: repositoryPath(path.replace("_git/", "")) },
        number: Number(number),
      }
    : null;
  return { kind: "web", url: raw, pullRequest };
}

export function readLink(raw: string, sessions: readonly LinkSession[]): ReadLink {
  const web = readWebLink(raw);
  if (web !== null) return web;
  const link = parseAppLink(raw);
  if (link === null) return { kind: "problem", title: LINK_FAILED, message: MALFORMED_LINK };
  if (link.kind === "pair") return { kind: "pair", url: link.url };
  if (link.kind === "new") {
    const parsed = parseNewThreadLink(link.search);
    return parsed.ok
      ? { kind: "new", link: parsed.value }
      : { kind: "problem", title: LINK_FAILED, message: `${parsed.error} ${translate("Nothing was changed.")}` };
  }
  if (!sessions.some((session) => session.id === link.session)) {
    return {
      kind: "problem",
      title: LINK_FAILED,
      message: msg(
        "This link names a thread that is not on this computer. Nothing was changed: your draft and the open thread are as they were.",
      ),
    };
  }
  const prompt = parseThreadLinkPrompt(link.search);
  return prompt.ok
    ? { kind: "thread", session: link.session, prompt: prompt.value, promptProblem: null }
    : {
        kind: "thread",
        session: link.session,
        prompt: null,
        promptProblem: `${prompt.error} ${translate("The thread's draft is as it was.")}`,
      };
}

/** What a new-session link leads to; each is one of T3 Code's branches. */
export type NewThreadDecision =
  /** A session already works on the link's pull request: open it. */
  | { kind: "session"; session: string }
  /** The link names no repository: a session without a project. */
  | { kind: "scratch" }
  /** No project here has the repository: the person clones it or goes on without a project. */
  | { kind: "missing-repository"; repository: PromptLinkRepository }
  /** The repository is here, and the link names a pull request: the person confirms before a session starts. */
  | { kind: "pull-request"; project: LinkProject; pullRequest: PromptLinkPullRequest }
  /** A new session in the project. */
  | { kind: "draft"; project: LinkProject };

const sameRepository = (remote: LinkRemote | null, repository: WebPullRequest["repository"]) =>
  remote !== null &&
  remote.host.toLowerCase() === repository.host &&
  `${remote.owner}/${remote.name}`.toLowerCase() === repository.path.toLowerCase();

/** The projects whose checkout is `repository`, the current session's first. */
export async function projectsOf(repository: WebPullRequest["repository"], world: LinkWorld): Promise<LinkProject[]> {
  const listed = await world.projects();
  const remotes = await Promise.all(listed.map((project) => world.remoteOf(project.path).catch(() => null)));
  const found = listed.filter((_, index) => sameRepository(remotes[index] ?? null, repository));
  return [
    ...found.filter((project) => project.path === world.currentProject),
    ...found.filter((project) => project.path !== world.currentProject),
  ];
}

export async function decideNewThreadLink(link: NewThreadLink, world: LinkWorld): Promise<NewThreadDecision> {
  const repository = link.kind === "new" ? link.repository : link.pullRequest.repository;
  if (repository === null) return { kind: "scratch" };
  const projects = await projectsOf(repository, world);
  if (link.kind === "pull-request") {
    const paths = new Set(projects.map((project) => project.path));
    for (const session of world.sessions) {
      if (!paths.has(session.project)) continue;
      const linked = await world.pullRequestsOf(session.id).catch(() => []);
      if (linked.some((pullRequest) => pullRequest.number === link.pullRequest.number)) {
        return { kind: "session", session: session.id };
      }
    }
  }
  const project = projects[0];
  if (project === undefined) return { kind: "missing-repository", repository };
  return link.kind === "pull-request"
    ? { kind: "pull-request", project, pullRequest: link.pullRequest }
    : { kind: "draft", project };
}

/** The draft a link fills: its prompt, and for a pull request without a checkout of its own the request's address. */
export function draftOf(link: NewThreadLink, withPullRequestUrl: boolean): LinkedPrompt | null {
  const extra = withPullRequestUrl && link.kind === "pull-request" ? link.pullRequest.url : "";
  const text = [link.prompt?.text, extra].filter(Boolean).join("\n\n");
  return text.length === 0 ? null : { text, hiddenCharacters: link.prompt?.hiddenCharacters ?? 0 };
}

export const repositoryName = promptLinkRepositoryName;
export const pullRequestName = (pullRequest: PromptLinkPullRequest) =>
  `${promptLinkRepositoryName(pullRequest.repository)}#${pullRequest.number}`;

/** The computer a pairing link names. With a one-time code the two computers are linked directly, at the link's own
 * address, as T3 Code pairs. Without one there is nothing to trade, so the computer is added by its Tailscale machine
 * name. `problem` is a message of the catalogs, or English. */
export type Pairing =
  | { ok: true; kind: "code"; origin: string; code: string }
  | { ok: true; kind: "machine"; origin: string; machine: string }
  | { ok: false; problem: string };

const nothingAdded = (reason: string) =>
  `${reason} ${translate("Nothing was added. You can add a computer by name in Settings → Environments.")}`;

export function readPairing(url: string, nameProblem: (name: string) => string): Pairing {
  const origin = pairingOrigin(url);
  if (origin === null)
    return { ok: false, problem: nothingAdded(translate("This pairing link has no http or https address.")) };
  const code = pairingCode(url);
  if (code !== null) {
    const unsafe = addressProblem(origin);
    if (unsafe) return { ok: false, problem: unsafe };
    return looksLikeCode(code)
      ? { ok: true, kind: "code", origin, code }
      : { ok: false, problem: msg("This link's pairing code does not read. Make a new link on that computer.") };
  }
  const host = new URL(origin).hostname;
  if (/^[\d.]+$/.test(host) || host.startsWith("[")) {
    return {
      ok: false,
      problem: nothingAdded(
        translate(
          "This pairing link names the address {host}. Agent adds a computer by its Tailscale machine name, not by an address.",
          { host },
        ),
      ),
    };
  }
  const machine = host.split(".")[0] ?? "";
  const problem = machine ? nameProblem(machine) : translate("The link names no computer.");
  if (problem) return { ok: false, problem: nothingAdded(problem) };
  return { ok: true, kind: "machine", origin, machine };
}

/** A prompt a link carried, waiting for the composer of its session to take it. */
export type PendingPrompt = {
  prompt: LinkedPrompt;
  /** The model the link asked for, for the composer to pick once the agent says which it offers. */
  model: string | null;
  /** The provider the model belongs to, as the link named it. */
  provider: string | null;
  /** What the person is told beside "Read it before you send.": a provider that is not set up here. */
  notes: readonly string[];
};

const pending = new Map<string, PendingPrompt>();
const watchers = new Set<() => void>();

/** The prompts that wait, by session. The composer of a session is the one that takes its prompt. */
export const pendingPrompts = {
  put(session: string, prompt: PendingPrompt) {
    pending.set(session, prompt);
    for (const watcher of watchers) watcher();
  },
  peek: (session: string): PendingPrompt | undefined => pending.get(session),
  /** Takes the prompt for `session`: it is placed once. */
  take(session: string): PendingPrompt | undefined {
    const waiting = pending.get(session);
    pending.delete(session);
    return waiting;
  },
  subscribe(watcher: () => void) {
    watchers.add(watcher);
    return () => void watchers.delete(watcher);
  },
  clear() {
    pending.clear();
  },
};

/** T3 Code's notes about a link's provider and model that this window cannot honour. */
export const providerNote = (provider: string) =>
  translate("The link asked for {provider}, which is not set up here, so your default agent is used.", { provider });
export const modelNote = (model: string, provider: string) =>
  translate("The link asked for {model}, which {provider} does not offer here, so its default model is used.", {
    model,
    provider,
  });

/** The agent a link's provider names, among those this window can start; matched by name, case ignored. */
export function agentFor<A extends { name: string }>(provider: string | null, agents: readonly A[]): A | null {
  if (provider === null) return null;
  return agents.find((agent) => agent.name.toLowerCase() === provider) ?? null;
}

type ModelChoice = { value: string; name: string };

/** The choice of a model picker a link's `model` names: by value first, then by the name shown, case ignored. */
export function modelChoiceFor<C extends ModelChoice>(model: string, choices: readonly C[]): C | null {
  const wanted = model.toLowerCase();
  return (
    choices.find((choice) => choice.value === model) ??
    choices.find((choice) => choice.value.toLowerCase() === wanted) ??
    choices.find((choice) => choice.name.toLowerCase() === wanted) ??
    null
  );
}

/** Runs `handle` on each queued item in arrival order, one at a time; items queued meanwhile follow. */
export function makeSequence<T>(handle: (item: T) => Promise<void>) {
  const queue: T[] = [];
  let running = false;
  const drain = async () => {
    if (running) return;
    running = true;
    try {
      for (let item = queue.shift(); item !== undefined; item = queue.shift()) {
        // One failing link must not hold the ones behind it.
        await handle(item).catch(() => undefined);
      }
    } finally {
      running = false;
    }
  };
  return {
    push(items: readonly T[]) {
      queue.push(...items);
      return drain();
    },
    get idle() {
      return !running && queue.length === 0;
    },
  };
}
