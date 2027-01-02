// Prompt links, after T3 Code's `packages/shared/src/promptLinks.ts` at 3f4e5a2: `agent://new?prompt=…` fills the draft
// of a new session, `agent://threads/<id>?prompt=…` the draft of that session. A link never sends, never picks a
// permission mode and never switches a branch: any web page can open one, so a person reads the prompt first.
// T3 Code routes its links through its hosted app; Agent has none, so a link is the `agent://` address itself.
import { translate } from "./internationalization";

export const PROMPT_LINK_MAX_PROMPT_LENGTH = 8_000;
export const LINK_SCHEME = "agent:";

export type PromptLinkRepository = {
  /** Lower case, as repository keys spell it. */
  host: string;
  /** The repository's path below the host, as written in the link: `owner/name`. */
  path: string;
  /** The repository's browser URL, which also clones it. */
  url: string;
};

export type PromptLinkPullRequest = { repository: PromptLinkRepository; number: number; url: string };

export type LinkedPrompt = { text: string; hiddenCharacters: number };

export type NewThreadLink =
  | {
      kind: "new";
      prompt: LinkedPrompt;
      repository: PromptLinkRepository | null;
      provider: string | null;
      model: string | null;
    }
  | { kind: "pull-request"; pullRequest: PromptLinkPullRequest; prompt: LinkedPrompt | null };

export type PromptLinkResult<T, E extends string = string> = { ok: true; value: T } | { ok: false; error: E };

export type PromptLinkError =
  | "prompt-too-long"
  | "prompt-only-hidden"
  | "unreadable-pull-request"
  | "missing-prompt"
  | "unreadable-repository";

// Hidden characters let models read instructions invisible to the person reviewing the prompt: controls (but tab and
// line feed), soft hyphen, fillers, bidi marks and overrides, zero-width characters, variation selectors, the byte order
// mark, shorthand and musical format controls, and the tag block. T3 Code's set, as code point ranges.
const HIDDEN_RANGES: readonly (readonly [number, number])[] = [
  [0x0000, 0x0008],
  [0x000b, 0x000c],
  [0x000e, 0x001f],
  [0x007f, 0x009f],
  [0x00ad, 0x00ad],
  [0x034f, 0x034f],
  [0x061c, 0x061c],
  [0x115f, 0x1160],
  [0x17b4, 0x17b5],
  [0x180b, 0x180f],
  [0x200b, 0x200c],
  [0x200e, 0x200f],
  [0x202a, 0x202e],
  [0x2060, 0x206f],
  [0x3164, 0x3164],
  [0xfe00, 0xfe0d],
  [0xfeff, 0xfeff],
  [0xffa0, 0xffa0],
  [0xfff0, 0xfffb],
  [0x1bca0, 0x1bca3],
  [0x1d173, 0x1d17a],
  [0xe0000, 0xe0fff],
];
const ZERO_WIDTH_JOINER = 0x200d;

function isHidden(codePoint: number): boolean {
  return HIDDEN_RANGES.some(([first, last]) => codePoint >= first && codePoint <= last);
}

/** A script as its approval shows it: a character a reader cannot see is written as its code. */
export function visibleScript(script: string): string {
  return Array.from(script, (character) => {
    const codePoint = character.codePointAt(0)!;
    const hidden = isHidden(codePoint) || codePoint === ZERO_WIDTH_JOINER || /[\r\u2028\u2029]/.test(character);
    return hidden ? `\\u{${codePoint.toString(16).padStart(4, "0")}}` : character;
  }).join("");
}

const SLASH_COMMAND = /^\/[^\s/]+(?:\s|$)/u;

const isEmojiPart = (codePoint: number | undefined) =>
  codePoint !== undefined &&
  ((codePoint >= 0x1f000 && codePoint <= 0x1faff) ||
    (codePoint >= 0x2190 && codePoint <= 0x2bff) ||
    codePoint === 0xfe0f);

/** A message's text as the composer sends it: no leading blank lines, no trailing space, a single line trimmed. */
export function trimMessageText(text: string): string {
  const trimmed = text.replace(/^\s*\n/u, "").trimEnd();
  const body = trimmed.trimStart();
  return trimmed.includes("\n") && !SLASH_COMMAND.test(body) ? trimmed : body;
}

/** The prompt a person can read in full: line ends as `\n`, invisible characters removed and counted. */
export function sanitizeLinkedPrompt(raw: string): LinkedPrompt {
  let hiddenCharacters = 0;
  const visible = Array.from(raw.replace(/\r\n?|[\u2028\u2029]/g, "\n"), (character) =>
    character.codePointAt(0)!,
  ).filter((codePoint) => {
    if (!isHidden(codePoint)) return true;
    hiddenCharacters++;
    return false;
  });
  const kept = visible.filter((codePoint, index) => {
    if (codePoint !== ZERO_WIDTH_JOINER) return true;
    // A joiner stays only inside an emoji sequence, where it draws one glyph.
    const joins = isEmojiPart(visible[index - 1]) && isEmojiPart(visible[index + 1]);
    if (!joins) hiddenCharacters++;
    return joins;
  });
  return { text: trimMessageText(String.fromCodePoint(...kept)), hiddenCharacters };
}

/** The hosts whose repositories a link may name: the public hosts Agent's source control views read. */
export const KNOWN_HOSTS: readonly string[] = ["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"];
// `owner/name` and `owner/name/123` (or `#123`) are short for GitHub.
const SHORT_FORM_HOST = "github.com";
const OWNER = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$/;
const NAME = /^[A-Za-z0-9._-]{1,100}$/;
/** What each host calls the page of a pull request, below the repository. */
const PULL_PATHS: Record<string, RegExp> = {
  "github.com": /^pull\/(\d+)$/,
  "gitlab.com": /^-\/merge_requests\/(\d+)$/,
  "bitbucket.org": /^pull-requests\/(\d+)$/,
  "codeberg.org": /^pulls\/(\d+)$/,
};

function shortFormRepositoryUrl(owner: string, name: string): string | null {
  const trimmedName = name.replace(/\.git$/i, "");
  return OWNER.test(owner) && NAME.test(trimmedName) && !/^\.+$/.test(trimmedName)
    ? `https://${SHORT_FORM_HOST}/${owner}/${trimmedName}`
    : null;
}

function parseHttpUrl(value: string): URL | null {
  let url: URL;
  try {
    url = new URL(value);
  } catch {
    return null;
  }
  if (url.protocol !== "https:" || url.username || url.password || url.port) return null;
  if (url.hostname.toLowerCase() === "www.github.com") url.hostname = "github.com";
  return url;
}

/** The repository a full URL names, on a host in `hosts`; null for any other host or a page that is not a repository. */
export function readRepositoryUrl(value: string, hosts: readonly string[] = KNOWN_HOSTS): PromptLinkRepository | null {
  const url = parseHttpUrl(value);
  if (!url || url.search || url.hash) return null;
  const host = url.hostname.toLowerCase();
  if (!hosts.includes(host)) return null;
  const parts = url.pathname.replace(/\/+$/u, "").replace(/^\/+/u, "").split("/");
  // GitLab nests groups; every other known host has exactly an owner and a name.
  if (parts.length < 2 || (parts.length > 2 && host !== "gitlab.com") || parts.includes("-")) return null;
  const name = parts.at(-1)!.replace(/\.git$/i, "");
  const owners = parts.slice(0, -1);
  if (!NAME.test(name) || /^\.+$/.test(name) || !owners.every((part) => NAME.test(part) && !/^\.+$/.test(part)))
    return null;
  const path = [...owners, name].join("/");
  return { host, path, url: `https://${host}/${path}` };
}

/** The pull request a full URL names, on a host in `hosts`. */
export function readPullRequestUrl(
  value: string,
  hosts: readonly string[] = KNOWN_HOSTS,
): PromptLinkPullRequest | null {
  const url = parseHttpUrl(value);
  if (!url) return null;
  const host = url.hostname.toLowerCase();
  const page = PULL_PATHS[host];
  if (!page || !hosts.includes(host)) return null;
  const parts = url.pathname.replace(/\/+$/u, "").replace(/^\/+/u, "").split("/");
  for (let cut = 2; cut < parts.length; cut++) {
    const number = page.exec(parts.slice(cut).join("/"))?.[1];
    if (!number) continue;
    const repository = readRepositoryUrl(`https://${host}/${parts.slice(0, cut).join("/")}`, hosts);
    if (!repository || !Number.isSafeInteger(Number(number)) || Number(number) < 1) return null;
    return { repository, number: Number(number), url: `${repository.url}/${parts.slice(cut).join("/")}` };
  }
  return null;
}

function readRepository(value: string, hosts: readonly string[]): PromptLinkRepository | null {
  const trimmed = value.trim();
  const short = /^([^/\s:]+)\/([^/\s]+)$/.exec(trimmed);
  const url = short?.[1] && short[2] ? shortFormRepositoryUrl(short[1], short[2]) : trimmed;
  return url === null ? null : readRepositoryUrl(url, hosts);
}

function readPullRequest(value: string, hosts: readonly string[]): PromptLinkPullRequest | null {
  const trimmed = value.trim();
  const short = /^([^/\s#:]+)\/([^/\s#]+)(?:\/|#)(\d+)$/.exec(trimmed);
  if (!short?.[1] || !short[2] || !short[3]) return readPullRequestUrl(trimmed, hosts);
  const repositoryUrl = shortFormRepositoryUrl(short[1], short[2]);
  return repositoryUrl === null ? null : readPullRequestUrl(`${repositoryUrl}/pull/${short[3]}`, hosts);
}

/** Why a link did not open, said so that the person knows nothing was changed. */
export function describePromptLinkError(error: PromptLinkError): string {
  switch (error) {
    case "prompt-too-long":
      return translate("This prompt is longer than {count} characters, so Agent did not open it.", {
        count: PROMPT_LINK_MAX_PROMPT_LENGTH.toLocaleString("en-US"),
      });
    case "prompt-only-hidden":
      return translate("This prompt had only hidden characters, so it may be malicious. Agent did not open it.");
    case "unreadable-pull-request":
      return translate("This link names a pull request Agent cannot read.");
    case "missing-prompt":
      return translate("This link has no prompt.");
    case "unreadable-repository":
      return translate("This link names a repository Agent cannot read.");
  }
}

export function readPrompt(params: URLSearchParams): PromptLinkResult<LinkedPrompt | null, PromptLinkError> {
  const raw = params.get("prompt");
  if (raw === null) return { ok: true, value: null };
  if (raw.length > PROMPT_LINK_MAX_PROMPT_LENGTH) return { ok: false, error: "prompt-too-long" };
  const prompt = sanitizeLinkedPrompt(raw);
  if (prompt.text.length === 0 && prompt.hiddenCharacters > 0) return { ok: false, error: "prompt-only-hidden" };
  return { ok: true, value: prompt.text.length > 0 ? prompt : null };
}

const optionalParam = (params: URLSearchParams, key: string) => params.get(key)?.trim() || null;

/** What an `agent://new` link asks for, from its query. */
export function parseNewThreadLink(
  search: string,
  hosts: readonly string[] = KNOWN_HOSTS,
): PromptLinkResult<NewThreadLink> {
  const params = new URLSearchParams(search);
  const prompt = readPrompt(params);
  if (!prompt.ok) return { ok: false, error: describePromptLinkError(prompt.error) };
  const pr = params.get("pr");
  if (pr !== null) {
    const pullRequest = readPullRequest(pr, hosts);
    if (pullRequest === null) return { ok: false, error: describePromptLinkError("unreadable-pull-request") };
    return { ok: true, value: { kind: "pull-request", pullRequest, prompt: prompt.value } };
  }
  if (prompt.value === null) return { ok: false, error: describePromptLinkError("missing-prompt") };
  const repo = params.get("repo");
  const repository = repo === null ? null : readRepository(repo, hosts);
  if (repo !== null && repository === null)
    return { ok: false, error: describePromptLinkError("unreadable-repository") };
  return {
    ok: true,
    value: {
      kind: "new",
      prompt: prompt.value,
      repository,
      provider: optionalParam(params, "provider")?.toLowerCase() ?? null,
      model: optionalParam(params, "model"),
    },
  };
}

/** The prompt a session link carries, if any. */
export function parseThreadLinkPrompt(search: string): PromptLinkResult<LinkedPrompt | null> {
  const prompt = readPrompt(new URLSearchParams(search));
  return prompt.ok ? prompt : { ok: false, error: describePromptLinkError(prompt.error) };
}

/** How a link names its repository to the person opening it: the host too, unless GitHub. */
export function promptLinkRepositoryName(repository: PromptLinkRepository): string {
  return repository.host === SHORT_FORM_HOST ? repository.path : `${repository.host}/${repository.path}`;
}

// A saved key's name, private file path and instructions belong to its
// originating session. Strip the whole chip before URL encoding, on every route.
function sharedPrompt(text: string): string {
  return text.replace(
    /\b[A-Za-z_][A-Za-z0-9_]{0,63} \(saved in `[^`\r\n]+[\\/]secrets[\\/]files[\\/][a-f0-9]{32}`; read it inside commands and never print it\)/gi,
    "",
  );
}

/** An `agent://new` link carrying `prompt`, and where it should open when given. */
export function buildNewThreadLink(input: {
  prompt: string;
  repository?: PromptLinkRepository | null;
  provider?: string | null;
  model?: string | null;
}): string {
  const params = new URLSearchParams();
  params.set("prompt", sharedPrompt(input.prompt));
  if (input.repository) {
    const { host, path, url } = input.repository;
    params.set("repo", host === SHORT_FORM_HOST ? path : url);
  }
  if (input.provider) params.set("provider", input.provider);
  if (input.provider && input.model) params.set("model", input.model);
  return `agent://new?${params}`;
}

/** The link that opens session `id` from anywhere on this computer: the chip link `Copy thread reference` copies. */
export function buildThreadLink(id: string, prompt?: string): string {
  if (prompt) prompt = sharedPrompt(prompt);
  const query = prompt ? `?${new URLSearchParams({ prompt })}` : "";
  return `agent://threads/${encodeURIComponent(id)}${query}`;
}

/** A shareable link to `prompt`, or null when the prompt cannot fit in one or is empty once cleaned. */
export function promptLinkFor(
  prompt: string,
  context?: { repository: PromptLinkRepository | null; provider: string | null; model: string | null },
): string | null {
  const trimmed = trimMessageText(sharedPrompt(prompt));
  if (trimmed.length > PROMPT_LINK_MAX_PROMPT_LENGTH) return null;
  if (sanitizeLinkedPrompt(trimmed).text.length === 0) return null;
  return buildNewThreadLink({ prompt: trimmed, ...context });
}

/** What an `agent://` link asks the window for. */
export type AppLink =
  | { kind: "new"; search: string }
  | { kind: "thread"; session: string; search: string }
  | { kind: "pair"; url: string };

const THREAD_PATH = /^\/([^/]+)\/?$/;

/**
 * Reads an `agent://` link. Null for anything else, for a host the window does not know and for a path with more to
 * it than the link kinds have: a malformed link opens nothing.
 */
export function parseAppLink(value: string): AppLink | null {
  let url: URL;
  try {
    url = new URL(value.trim());
  } catch {
    return null;
  }
  if (url.protocol !== LINK_SCHEME || url.username || url.password || url.port || url.hash) return null;
  const bare = url.pathname === "" || url.pathname === "/";
  if (url.host === "new") return bare ? { kind: "new", search: url.search } : null;
  if (url.host === "threads") {
    const session = THREAD_PATH.exec(url.pathname)?.[1];
    if (!session) return null;
    try {
      return { kind: "thread", session: decodeURIComponent(session), search: url.search };
    } catch {
      return null;
    }
  }
  if (url.host === "pair") {
    const pairing = url.searchParams.get("url")?.trim();
    return bare && pairing ? { kind: "pair", url: pairing } : null;
  }
  return null;
}

/** The machine a pairing link names, with its scheme, so a plain HTTP backend is not mistaken for HTTPS. */
export function pairingOrigin(pairingUrl: string): string | null {
  try {
    const url = new URL(pairingUrl);
    return url.protocol === "https:" || url.protocol === "http:" ? url.origin : null;
  } catch {
    return null;
  }
}

/** The one-time code a pairing link carries as T3 Code's does, `#token=` or `?token=`; null when it has none. */
export function pairingCode(pairingUrl: string): string | null {
  const url = new URL(pairingUrl);
  return new URLSearchParams(url.hash.slice(1)).get("token")?.trim() || url.searchParams.get("token")?.trim() || null;
}

/** The link that pairs another computer's Agent with the one at `address`, by a code made there. */
export const pairingLink = (address: string, code: string): string =>
  `agent://pair?${new URLSearchParams({ url: `${address}/pair#token=${code.replaceAll("-", "")}` })}`;
