import { cloneHosts, type Offers } from "./forge-offers";
import type { Provider } from "./forge-ipc";
import { msg, translate, type Translate } from "./internationalization";
// What the Add project palette decides without the app: paths typed and browsed, folder filtering and Tab
// completion, clone URLs and destinations, new project folder names, the Sources rows and clone progress text.
// Ported from T3 Code 0.1.18-nightly.20261220.6517 (packages/shared/src/path.ts, cloneUrl.ts, searchRanking.ts,
// packages/client-runtime/src/state/{filesystem,projects}.ts and operations/projects.ts) so both behave alike.

import type { BrowseEntry, ClonePhase, CloneSnapshot_Serialize, CloneStage } from "./bindings";

// The app's own types, as `ade/host/src/project_sources` sends them.
export type { BrowseEntry, ClonePhase, CloneStage };
export type CloneSnapshot = CloneSnapshot_Serialize;

// ---------------------------------------------------------------------------------------------------------------
// Paths

export function isWindowsPlatform(platform: string): boolean {
  return /^win(dows)?/i.test(platform);
}

export function isWindowsDrivePath(value: string): boolean {
  return /^[a-zA-Z]:([/\\]|$)/.test(value);
}

export function isUncPath(value: string): boolean {
  return value.startsWith("\\\\");
}

export function isWindowsAbsolutePath(value: string): boolean {
  return isUncPath(value) || isWindowsDrivePath(value);
}

export function isAbsolutePath(value: string): boolean {
  return value.startsWith("/") || isWindowsAbsolutePath(value);
}

/** Both `~/` and `~\` home prefixes are expanded by the app. */
export function isHostPath(value: string): boolean {
  return isAbsolutePath(value) || value.startsWith("~/") || value.startsWith("~\\");
}

export function isExplicitRelativePath(value: string): boolean {
  return (
    value === "." ||
    value === ".." ||
    value.startsWith("./") ||
    value.startsWith("../") ||
    value.startsWith(".\\") ||
    value.startsWith("..\\")
  );
}

function isRootPath(value: string): boolean {
  // Bare C: means the current directory on C, not its root; require the drive separator.
  return value === "/" || value === "\\" || /^[a-zA-Z]:[/\\]$/.test(value);
}

function trimTrailingPathSeparators(value: string): string {
  if (value.length === 0 || isRootPath(value) || /^[a-zA-Z]:$/.test(value)) {
    return value;
  }
  const trimmed = value.startsWith("/") ? value.replace(/\/+$/g, "") : value.replace(/[\\/]+$/g, "");
  if (trimmed.length === 0) {
    return value;
  }
  return /^[a-zA-Z]:$/.test(trimmed) ? `${trimmed}\\` : trimmed;
}

export function normalizeProjectPathForDispatch(value: string): string {
  return trimTrailingPathSeparators(value.trim());
}

export function normalizeProjectPathForComparison(value: string): string {
  const normalized = normalizeProjectPathForDispatch(value);
  if (isWindowsDrivePath(normalized) || isUncPath(normalized)) {
    return normalized.replaceAll("/", "\\").toLowerCase();
  }
  return normalized;
}

export const collapsePosixRoot = (value: string, platform: string): string =>
  isWindowsPlatform(platform) ? value : value.replace(/^\/{2,}/, "/");

function getAbsolutePathKind(value: string): "unix" | "windows" | null {
  if (isWindowsDrivePath(value) || isUncPath(value)) {
    return "windows";
  }
  if (value.startsWith("/")) {
    return "unix";
  }
  return null;
}

export function preferredPathSeparator(value: string): "/" | "\\" {
  const absolutePathKind = getAbsolutePathKind(value);
  if (absolutePathKind === "windows") return "\\";
  if (absolutePathKind === "unix") return "/";
  return value.includes("\\") ? "\\" : "/";
}

export function hasTrailingPathSeparator(value: string): boolean {
  return (getAbsolutePathKind(value) === "unix" ? /\/$/ : /[\\/]$/).test(value);
}

function splitPathSegments(value: string, separator: "/" | "\\"): string[] {
  return value.split(separator === "/" ? /\/+/ : /[\\/]+/).filter(Boolean);
}

function getLastPathSeparatorIndex(value: string): number {
  if (getAbsolutePathKind(value) === "unix") {
    return value.lastIndexOf("/");
  }
  return Math.max(value.lastIndexOf("/"), value.lastIndexOf("\\"));
}

function splitAbsolutePath(value: string): { root: string; separator: "/" | "\\"; segments: string[] } | null {
  if (isWindowsDrivePath(value)) {
    const root = `${value.slice(0, 2)}\\`;
    const segments = splitPathSegments(value.slice(root.length), "\\");
    return { root, separator: "\\", segments };
  }
  if (isUncPath(value) || /^\/\/(?!\/)/.test(value)) {
    const separator = isUncPath(value) ? "\\" : "/";
    const [server, share, ...segments] = splitPathSegments(value, separator);
    if (!server || !share) return null;
    return { root: `${separator}${separator}${server}${separator}${share}${separator}`, separator, segments };
  }
  if (value.startsWith("/")) {
    return { root: "/", separator: "/", segments: splitPathSegments(value.slice(1), "/") };
  }
  return null;
}

/** Whether the query names a folder to browse rather than text to search. */
export function isFilesystemBrowseQuery(value: string, platform = ""): boolean {
  const allowWindowsPaths = isWindowsPlatform(platform);
  return (
    value.startsWith("./") ||
    value.startsWith("../") ||
    value.startsWith(".\\") ||
    value.startsWith("..\\") ||
    value.startsWith("/") ||
    value.startsWith("~/") ||
    (allowWindowsPaths && isWindowsAbsolutePath(value))
  );
}

export function isUnsupportedWindowsProjectPath(value: string, platform: string): boolean {
  return isWindowsAbsolutePath(value) && !isWindowsPlatform(platform);
}

/** The path the app is given: `./` and `../` resolved against `cwd`, `.` and `..` segments folded. */
export function resolveProjectPathForDispatch(value: string, cwd: string | null | undefined, platform: string): string {
  const trimmedValue = collapsePosixRoot(value.trim(), platform);
  const relativeTo = isExplicitRelativePath(trimmedValue) ? cwd : null;
  // The app expands `~/`, so it is a root of its own, and `..` cannot leave it here.
  const base =
    !relativeTo && trimmedValue.startsWith("~/")
      ? { root: "~/", separator: "/" as const, segments: splitPathSegments(trimmedValue.slice(2), "/") }
      : splitAbsolutePath(normalizeProjectPathForDispatch(relativeTo || trimmedValue));
  if (!base) {
    return normalizeProjectPathForDispatch(trimmedValue);
  }
  const segments = relativeTo ? [...base.segments, ...splitPathSegments(trimmedValue, base.separator)] : base.segments;
  if (!relativeTo && !segments.some((segment) => segment === "." || segment === "..")) {
    return normalizeProjectPathForDispatch(trimmedValue);
  }
  const nextSegments: string[] = [];
  for (const segment of segments) {
    if (segment === ".") continue;
    if (segment === "..") {
      // `~/..` is the home folder's parent, which the app resolves; keep it.
      const last = nextSegments.at(-1);
      if (base.root === "~/" && (last === undefined || last === "..")) nextSegments.push(segment);
      else nextSegments.pop();
      continue;
    }
    nextSegments.push(segment);
  }
  return normalizeProjectPathForDispatch(`${base.root}${nextSegments.join(base.separator)}`);
}

/**
 * A folder picked in a native dialog is a physical path, so trimming it can name its sibling. Project roots are
 * stored trimmed, so POSIX paths ending in whitespace cannot be added as picked.
 */
export function isUnrepresentablePickedProjectPath(value: string, platform: string): boolean {
  if (isWindowsPlatform(platform)) return false;
  // Some pickers append a separator: `/srv/demo /` still ends at a folder named `demo `.
  const path = value.replace(/\/+$/, "");
  return path !== path.trim();
}

export function inferProjectTitleFromPath(value: string): string {
  const normalized = normalizeProjectPathForDispatch(value);
  const absolutePath = splitAbsolutePath(normalized);
  if (absolutePath) {
    const rootName =
      absolutePath.separator === "/" || isUncPath(normalized)
        ? splitPathSegments(absolutePath.root, absolutePath.separator).findLast(Boolean)
        : undefined;
    return absolutePath.segments.findLast(Boolean) ?? rootName ?? normalized;
  }
  const segments = normalized.split(/[/\\]/);
  return segments.findLast(Boolean) ?? normalized;
}

export function appendBrowsePathSegment(currentPath: string, segment: string): string {
  const separator = preferredPathSeparator(currentPath);
  return `${getBrowseDirectoryPath(currentPath)}${segment}${separator}`;
}

export function getBrowseLeafPathSegment(currentPath: string): string {
  const lastSeparatorIndex = getLastPathSeparatorIndex(currentPath);
  return currentPath.slice(lastSeparatorIndex + 1);
}

export function getBrowseDirectoryPath(currentPath: string): string {
  if (hasTrailingPathSeparator(currentPath)) {
    return currentPath;
  }
  const lastSeparatorIndex = getLastPathSeparatorIndex(currentPath);
  return lastSeparatorIndex < 0 ? currentPath : currentPath.slice(0, lastSeparatorIndex + 1);
}

export function ensureBrowseDirectoryPath(currentPath: string): string {
  const trimmed = currentPath.trim();
  if (trimmed.length === 0 || hasTrailingPathSeparator(trimmed)) {
    return trimmed;
  }
  return `${trimmed}${preferredPathSeparator(trimmed)}`;
}

export function getBrowseParentPath(currentPath: string): string | null {
  const trimmed = normalizeProjectPathForDispatch(currentPath);
  const absolutePath = splitAbsolutePath(trimmed);
  if (absolutePath) {
    if (absolutePath.segments.length === 0) return null;
    if (absolutePath.segments.length === 1) return absolutePath.root;
    const parentSegments = absolutePath.segments.slice(0, -1).join(absolutePath.separator);
    return `${absolutePath.root}${parentSegments}${absolutePath.separator}`;
  }
  const separator = preferredPathSeparator(currentPath);
  const lastSeparatorIndex = getLastPathSeparatorIndex(trimmed);
  if (lastSeparatorIndex < 0) return null;
  if (lastSeparatorIndex === 2 && /^[a-zA-Z]:/.test(trimmed)) {
    return `${trimmed.slice(0, 2)}${separator}`;
  }
  return trimmed.slice(0, lastSeparatorIndex + 1);
}

export function canNavigateUp(currentPath: string): boolean {
  return hasTrailingPathSeparator(currentPath) && getBrowseParentPath(currentPath) !== null;
}

export function getFilesystemBrowsePath(query: string, platform = "", enabled = true) {
  const isBrowsing = enabled && isFilesystemBrowseQuery(query, platform);
  // A bare drive has no separator, so it would otherwise filter its own listing by "D:".
  const browseQuery = /^[a-zA-Z]:$/.test(query) ? `${query}\\` : collapsePosixRoot(query, platform);
  const directoryPath = isBrowsing ? getBrowseDirectoryPath(browseQuery) : "";
  const filterQuery = isBrowsing && !hasTrailingPathSeparator(browseQuery) ? getBrowseLeafPathSegment(browseQuery) : "";
  const parentPath = isBrowsing ? getBrowseParentPath(directoryPath) : null;
  return {
    isBrowsing,
    directoryPath,
    filterQuery,
    parentPath,
    canBrowseUp: isBrowsing && canNavigateUp(directoryPath),
  };
}

/** Where Add project starts browsing: `~/` without a configured folder; a bare relative folder is under home. */
export function getAddProjectInitialQuery(baseDirectory: string | null | undefined): string {
  const trimmed = baseDirectory?.trim() ?? "";
  if (trimmed.length === 0) return "~/";
  const isAnchored =
    trimmed === "~" || isAbsolutePath(trimmed) || trimmed.startsWith("~/") || isExplicitRelativePath(trimmed);
  return ensureBrowseDirectoryPath(isAnchored ? trimmed : `~/${trimmed}`);
}

// Finder and Explorer copy a path ready for a shell: `'/a b'`, `/a\'s\ b`, or `"C:\a b"`.
const QUOTED_PATH_AT_END = /(?:'((?:[^']|'\\'')+)'|"([a-zA-Z]:[^"]*|\\\\[^"]*)"|"((?:[^"\\]|\\[\s\S])+)")\s*$/;
const SHELL_ESCAPE = /\\([\s'"\\()[\]{}<>|&;$`!*?#~^=,])/g;
// Inside POSIX double quotes a backslash only escapes these; `"\q"` keeps its backslash.
const DOUBLE_QUOTED_ESCAPE = /\\(["\\$`])/g;

function isPastedFolderPath(value: string): boolean {
  return isAbsolutePath(value) || value.startsWith("~/");
}

/**
 * What a folder box holds after a change. A full path pasted into it replaces the box, even after the text already
 * there, because `~/'/a b'` would create that nested folder.
 */
export function resolvePastedPath(previous: string, next: string): string {
  const isTyping = next.startsWith(previous) ? next.length === previous.length + 1 : previous.startsWith(next);
  if (isTyping) return next;

  const match = QUOTED_PATH_AT_END.exec(next);
  // Text before the quote that wasn't in the box is a search, not a folder to paste after.
  if (match && previous.startsWith(next.slice(0, match.index).trimEnd())) {
    const quoted =
      match[1]?.replaceAll("'\\''", "'") ?? match[2] ?? match[3]?.replace(DOUBLE_QUOTED_ESCAPE, "$1") ?? "";
    if (isPastedFolderPath(quoted)) return quoted;
  }

  // Without a trailing separator, `/a` then `/a/b` is a longer path, not one pasted after a folder.
  const afterFolder = /[/\\]$/.test(previous) && next.startsWith(previous);
  const path = afterFolder ? next.slice(previous.length) : next;
  if (!isPastedFolderPath(path)) return next;
  // `\` separates folders in Windows paths, so it only escapes in `/` and `~/` paths.
  if (isWindowsAbsolutePath(path)) return path;
  const hasNetworkShare = /^\/[/\\][^/\\,]+[/\\]+[^/\\]+(?:[/\\]|$)/.test(path);
  return path.replace(SHELL_ESCAPE, (found, char: string) => (char === "," && hasNetworkShare ? found : char));
}

// ---------------------------------------------------------------------------------------------------------------
// Folder filtering and Tab completion

const BROWSE_BOUNDARY_MARKERS = [" ", "-", "_", "."];

function lengthPenalty(value: string, query: string): number {
  return Math.min(64, Math.max(0, value.length - query.length));
}

function findBoundaryMatchIndex(value: string, query: string, boundaryMarkers: readonly string[]): number | null {
  let bestIndex: number | null = null;
  for (const marker of boundaryMarkers) {
    const index = value.indexOf(`${marker}${query}`);
    if (index === -1) continue;
    const matchIndex = index + marker.length;
    if (bestIndex === null || matchIndex < bestIndex) bestIndex = matchIndex;
  }
  return bestIndex;
}

/** A fuzzy subsequence match's cost, or null: earlier, tighter and shorter is better. */
export function scoreSubsequenceMatch(value: string, query: string): number | null {
  if (!query) return 0;
  let queryIndex = 0;
  let queryCodePoint = query.codePointAt(0)!;
  let firstMatchIndex = -1;
  let previousMatchIndex = -1;
  let gapPenalty = 0;
  // indexOf could land on half of a surrogate pair, so a lone surrogate keeps the full scan.
  const isLoneSurrogate = queryCodePoint >= 0xd800 && queryCodePoint <= 0xdfff;
  const scanStart = isLoneSurrogate ? 0 : value.indexOf(String.fromCodePoint(queryCodePoint));
  if (scanStart === -1) return null;
  for (let valueIndex = scanStart, valueStep = 1; valueIndex < value.length; valueIndex += valueStep) {
    const valueCodePoint = value.codePointAt(valueIndex)!;
    valueStep = valueCodePoint > 0xffff ? 2 : 1;
    if (valueCodePoint !== queryCodePoint) continue;
    if (firstMatchIndex === -1) firstMatchIndex = valueIndex;
    if (previousMatchIndex !== -1) gapPenalty += valueIndex - previousMatchIndex - 1;
    previousMatchIndex = valueIndex + valueStep - 1;
    queryIndex += valueStep;
    if (queryIndex === query.length) {
      const spanPenalty = previousMatchIndex - firstMatchIndex + 1 - query.length;
      return firstMatchIndex * 2 + gapPenalty * 3 + spanPenalty + Math.min(64, value.length - query.length);
    }
    queryCodePoint = query.codePointAt(queryIndex)!;
  }
  return null;
}

/** Match tiers that never overlap: exact, prefix, word boundary, substring, then fuzzy. Lower is better. */
export function scoreFolderName(value: string, query: string): number | null {
  if (!value || !query) return null;
  const penalty = lengthPenalty(value, query);
  if (value === query) return 0;
  if (value.startsWith(query)) return 1000 + penalty;
  const includesIndex = value.indexOf(query);
  if (includesIndex !== -1) {
    const boundaryIndex = findBoundaryMatchIndex(value, query, BROWSE_BOUNDARY_MARKERS);
    if (boundaryIndex !== null) return 2000 + boundaryIndex * 2 + penalty;
    return 3000 + includesIndex * 2 + penalty;
  }
  const fuzzy = scoreSubsequenceMatch(value, query);
  return fuzzy === null ? null : 4000 + fuzzy;
}

export function filterFilesystemBrowseEntries<Entry extends BrowseEntry>(entries: readonly Entry[], query: string) {
  // macOS Finder stores names decomposed (NFD), while typed text is composed (NFC).
  const normalizedQuery = query.normalize("NFC");
  const lowerQuery = query.toLowerCase();
  const lowerNormalizedQuery = normalizedQuery.toLowerCase();
  const showHidden = query.startsWith(".");
  const candidates = entries.filter((entry) => showHidden || !entry.name.startsWith("."));
  const matches: Array<{ entry: Entry; score: number }> = [];
  if (lowerQuery.length > 0) {
    for (const entry of candidates) {
      const rawScore = scoreFolderName(entry.name.toLowerCase(), lowerQuery);
      const normalizedName = entry.name.normalize("NFC");
      const normalizedScore =
        normalizedName === entry.name && lowerNormalizedQuery === lowerQuery
          ? rawScore
          : scoreFolderName(normalizedName.toLowerCase(), lowerNormalizedQuery);
      const best =
        rawScore === null ? normalizedScore : normalizedScore === null ? rawScore : Math.min(rawScore, normalizedScore);
      if (best !== null) matches.push({ entry, score: best });
    }
  }
  const visibleEntries =
    lowerQuery.length === 0
      ? candidates
      : matches.sort((left, right) => left.score - right.score).map((match) => match.entry);
  const normalizedMatches = visibleEntries.filter((entry) => entry.name.normalize("NFC") === normalizedQuery);
  const exactEntry =
    query.length > 0
      ? (visibleEntries.find((entry) => entry.name === query) ??
        (normalizedMatches.length === 1 ? normalizedMatches[0]! : null))
      : null;
  return { visibleEntries, exactEntry };
}

/** The clone destination's own folder stays listed while its name is the leaf being typed. */
export function filterPinnedBrowseEntries<Entry extends BrowseEntry>(input: {
  browseEntries: readonly Entry[];
  filterQuery: string;
  pinnedDirectoryName: string;
  caseSensitive: boolean;
}) {
  const namesMatch = (left: string, right: string) =>
    input.caseSensitive ? left === right : left.toLowerCase() === right.toLowerCase();
  const visibleFilterQuery = namesMatch(input.filterQuery, input.pinnedDirectoryName) ? "" : input.filterQuery;
  const { visibleEntries } = filterFilesystemBrowseEntries(input.browseEntries, visibleFilterQuery);
  const normalizedFilterQuery = input.filterQuery.normalize("NFC");
  const normalizedMatches = input.browseEntries.filter((entry) =>
    namesMatch(entry.name.normalize("NFC"), normalizedFilterQuery),
  );
  const exactEntry =
    input.filterQuery.length > 0
      ? (input.browseEntries.find((entry) => namesMatch(entry.name, input.filterQuery)) ??
        (normalizedMatches.length === 1 ? normalizedMatches[0]! : null))
      : null;
  return { visibleEntries, exactEntry };
}

/** The longest cut at or before `end` code points that splits no grapheme (an accent, an emoji, a joined pair). */
function graphemeCut(characters: readonly string[], end: number): number {
  const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });
  let cut = 0;
  for (const { segment } of segmenter.segment(characters.join(""))) {
    const count = Array.from(segment).length;
    if (cut + count > end) break;
    cut += count;
  }
  return cut;
}

function sharedNamePrefix(
  entries: readonly BrowseEntry[],
  lowerQuery: string,
  spell: (name: string) => string,
): string | null {
  const [first, ...rest] = entries;
  if (first === undefined) return null;
  const firstCharacters = Array.from(spell(first.name));
  const allCharacters = [firstCharacters];
  let length = firstCharacters.length;
  for (const entry of rest) {
    const characters = Array.from(spell(entry.name));
    allCharacters.push(characters);
    let common = 0;
    while (common < length && firstCharacters[common]?.toLowerCase() === characters[common]?.toLowerCase()) common += 1;
    length = common;
    if (length === 0) return null;
  }
  let settled = false;
  while (!settled && length > 0) {
    settled = true;
    for (const characters of allCharacters) {
      const cut = graphemeCut(characters, length);
      if (cut < length) {
        length = cut;
        if (length === 0) return null;
        settled = false;
      }
    }
  }
  const name = firstCharacters.slice(0, length).join("");
  const lowerName = name.toLowerCase();
  return lowerName.length > lowerQuery.length &&
    entries.every((entry) => spell(entry.name).toLowerCase().startsWith(lowerName))
    ? name
    : null;
}

/** Shell-style Tab: a single match enters the directory, several extend to their common prefix. */
export function getFilesystemBrowseTabCompletion(
  visibleEntries: readonly BrowseEntry[],
  filterQuery: string,
): { readonly name: string; readonly isComplete: boolean } | null {
  const lowerQuery = filterQuery.toLowerCase();
  const lowerNormalizedQuery = filterQuery.normalize("NFC").toLowerCase();
  const prefixEntries = visibleEntries.filter(
    (entry) =>
      entry.name.toLowerCase().startsWith(lowerQuery) ||
      entry.name.normalize("NFC").toLowerCase().startsWith(lowerNormalizedQuery),
  );
  const [first, ...rest] = prefixEntries;
  if (first === undefined) return null;
  if (rest.length === 0) return { name: first.name, isComplete: true };
  const rawName = sharedNamePrefix(prefixEntries, lowerQuery, (entryName) => entryName);
  if (rawName !== null) {
    const lowerNormalizedRawName = rawName.normalize("NFC").toLowerCase();
    if (
      rawName.toLowerCase().startsWith(lowerQuery) ||
      (lowerNormalizedRawName.length > lowerNormalizedQuery.length &&
        lowerNormalizedRawName.startsWith(lowerNormalizedQuery))
    )
      return { name: rawName, isComplete: false };
  }
  // A shared accented prefix spelled decomposed (macOS) and composed has no raw match; compare composed forms.
  const composedName = sharedNamePrefix(prefixEntries, lowerNormalizedQuery, (entryName) => entryName.normalize("NFC"));
  return composedName?.toLowerCase().startsWith(lowerNormalizedQuery)
    ? { name: composedName, isComplete: false }
    : null;
}

const folderCollator = new Intl.Collator(undefined, { numeric: true });

/** Folders as the app lists them: in the user's language order, numbers by value (`v2` before `v10`). */
export function sortBrowseEntries<Entry extends BrowseEntry>(entries: readonly Entry[]): Entry[] {
  return [...entries].sort((left, right) => folderCollator.compare(left.name, right.name));
}

// ---------------------------------------------------------------------------------------------------------------
// Clone URLs and destinations

export type CloneProtocol = "ssh" | "https";

const SCP_LIKE_URL = /^(?:[^@/\s]+@)?(\[[^\]@/\s]+\]|[^:/\s[\]]+):(?!\/\/)(.+)$/;
const SSH_URL = /^ssh:\/\/(?:[^/\s]*@)?(\[[^\]@/\s]+\]|[^@:/\s]+)(:\d+)?\/(.+)$/;
const HTTPS_URL = /^https?:\/\/(?:[^/\s]*@)?(\[[^\]@/\s]+\]|[^@:/\s]+)(:\d+)?\/(.+)$/;

export function cloneUrlProtocol(url: string): CloneProtocol | null {
  const trimmed = url.trim();
  if (isWindowsDrivePath(trimmed)) return null;
  if (SSH_URL.test(trimmed)) return "ssh";
  if (HTTPS_URL.test(trimmed)) return "https";
  if (SCP_LIKE_URL.test(trimmed)) return "ssh";
  return null;
}

export function isScpLikeCloneUrl(url: string): boolean {
  const trimmed = url.trim();
  return !isWindowsDrivePath(trimmed) && SCP_LIKE_URL.test(trimmed);
}

const REPOSITORY_SHORTHAND = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})\/[A-Za-z0-9._-]+(?:\.git)?$/;
const GITHUB_REPOSITORY_PAGE = /^\/([^/]+\/[^/]+)\/(?:tree|blob|pull|issues|commit)\/[^/]/u;
/** Owner present, repository name missing: `owner/` or `owner//`. */
const INCOMPLETE_GITHUB_OWNER_PATH = /^[A-Za-z0-9](?:[A-Za-z0-9_-]{0,38})\/+$/;

/** A GitHub page inside a repository (a file, a pull request) names the repository to clone. */
function githubRepositoryUrlFromPage(text: string): string | null {
  let url: URL;
  try {
    url = new URL(text);
  } catch {
    return null;
  }
  const host = url.hostname.toLowerCase();
  if (host !== "github.com" && host !== "www.github.com") return null;
  const repository = GITHUB_REPOSITORY_PAGE.exec(url.pathname)?.[1];
  if (!repository) return null;
  // Keeps the credentials and port a private clone relies on.
  url.pathname = `/${repository}`;
  url.search = "";
  url.hash = "";
  return url.href;
}

/** `owner/repo` is GitHub's; a GitHub page URL becomes its repository; anything else is cloned as typed. */
export function normalizePastedCloneUrl(input: string): string {
  const trimmed = input.trim();
  if (REPOSITORY_SHORTHAND.test(trimmed)) {
    return `https://github.com/${trimmed.endsWith(".git") ? trimmed : `${trimmed}.git`}`;
  }
  return githubRepositoryUrlFromPage(trimmed) ?? trimmed;
}

export type RemoteSource = "url" | Provider;

export function githubIncompleteOwnerRepositoryMessage(source: RemoteSource, input: string): string | null {
  if (source !== "github") return null;
  if (!INCOMPLETE_GITHUB_OWNER_PATH.test(input.trim())) return null;
  return "Enter the full owner/repository name.";
}

function withoutScpQuery(url: string): string {
  const query = url.indexOf("?");
  return query === -1 ? url : url.slice(0, query);
}

/** The folder a clone gets: the repository's name without `.git`, or "" when the URL names no repository. */
export function getCloneDirectoryName(repositoryOrRemoteUrl: string | null | undefined): string {
  const trimmed = (repositoryOrRemoteUrl ?? "").trim();
  // Local paths keep both delimiters. SSH remotes keep a literal # in the repository path.
  const isLocalPath = !trimmed.includes("://") && (isHostPath(trimmed) || isExplicitRelativePath(trimmed));
  const withoutQuery = isLocalPath
    ? trimmed
    : isScpLikeCloneUrl(trimmed)
      ? withoutScpQuery(trimmed)
      : trimmed.split(cloneUrlProtocol(trimmed) === "ssh" ? "?" : /[?#]/, 1)[0]!;
  const schemeIndex = withoutQuery.indexOf("://");
  const hasHost = (schemeIndex >= 0 && !/^file:\/\/\//i.test(withoutQuery)) || /^[^/\\:]+@[^/\\:]+:/.test(withoutQuery);
  const pathPart = schemeIndex >= 0 ? withoutQuery.slice(schemeIndex + "://".length) : withoutQuery;
  const segments = pathPart.split(/[/\\:]+/).filter((segment) => segment.trim().length > 0);
  if (hasHost && segments.length < 2) return "";
  const lastSegment = segments.at(-1)?.trim() ?? "";
  if (hasHost && segments.length === 2 && /^\d+$/.test(lastSegment)) return "";
  const name = lastSegment.endsWith(".git") ? lastSegment.slice(0, -".git".length) : lastSegment;
  return name === "." || name === ".." ? "" : name;
}

// Parse the remote path before URL normalization can hide dot segments. Local clones keep their leaf.
export function getCloneDirectoryPath(remote: string, ghq: boolean, repository = remote): string {
  const leaf = getCloneDirectoryName(repository);
  if (!ghq) return leaf;
  const raw = remote.trim();
  const scp = isScpLikeCloneUrl(raw) ? /^(?:[^/@:]+@)?([^/:]+):(.+)$/.exec(raw) : null;
  const url = /^(?:git|ssh|https?):\/\/([^/]+)\/(.+)$/i.exec(raw);
  if (!scp && !url) return leaf;
  try {
    const host = scp ? scp[1]!.toLowerCase() : new URL(raw).hostname.toLowerCase();
    const path = scp
      ? withoutScpQuery(scp[2]!)
      : decodeURIComponent(url![2]!.split(/^ssh:/i.test(raw) ? "?" : /[?#]/, 1)[0]!);
    const parts = path.split("/").filter(Boolean);
    if (!parts.length) return leaf;
    parts[parts.length - 1] = parts.at(-1)!.replace(/\.git$/, "");
    const segments = [host, ...parts];
    if (
      segments.some(
        (part) =>
          !part ||
          /[\\:*?"<>|\p{Cc}]|[ .]$/u.test(part) ||
          /^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\.|$)/i.test(part),
      )
    )
      return leaf;
    return segments.join("/");
  } catch {
    return leaf;
  }
}

export function getCloneDestinationPath(directoryPath: string, directoryName: string | null | undefined): string {
  const name = directoryName?.trim() ?? "";
  if (name.length === 0) return directoryPath;
  const base = ensureBrowseDirectoryPath(directoryPath);
  return `${base}${base.endsWith("\\") ? name.replaceAll("/", "\\") : name}`;
}

/** Entering a folder while choosing a clone destination keeps the clone's own folder at the end. */
export function getCloneDestinationBrowsePath(input: {
  browseDirectoryPath: string;
  selectedDirectoryName: string;
  cloneDirectoryName: string;
  caseSensitive: boolean;
}): string {
  const selectedDirectoryPath = appendBrowsePathSegment(input.browseDirectoryPath, input.selectedDirectoryName);
  const selectedDirectoryMatches = input.caseSensitive
    ? input.selectedDirectoryName === input.cloneDirectoryName
    : input.selectedDirectoryName.toLowerCase() === input.cloneDirectoryName.toLowerCase();
  return selectedDirectoryMatches
    ? selectedDirectoryPath
    : getCloneDestinationPath(selectedDirectoryPath, input.cloneDirectoryName);
}

/** A folder picked natively that is already named after the repository stays that folder, not repo/repo. */
export function getCloneDestinationForPickedFolder(input: {
  pickedPath: string;
  cloneDirectoryName: string;
  caseSensitive: boolean;
}): string {
  const parentPath = getBrowseParentPath(input.pickedPath);
  if (parentPath === null) return getCloneDestinationPath(input.pickedPath, input.cloneDirectoryName);
  return getCloneDestinationBrowsePath({
    browseDirectoryPath: parentPath,
    selectedDirectoryName: inferProjectTitleFromPath(input.pickedPath),
    cloneDirectoryName: input.cloneDirectoryName,
    caseSensitive: input.caseSensitive,
  });
}

// ---------------------------------------------------------------------------------------------------------------
// New project folder names

// Windows refuses these as file names, with or without an extension.
const WINDOWS_RESERVED_NAME = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])$/;

// Latin letters NFKD leaves whole (ł, ø, ß) or splits with a spacing mark (Ŀ, ŉ).
const LATIN_FOLDS: Record<string, string> = {
  Ŀ: "L",
  ŀ: "l",
  ŉ: "n",
  Đ: "D",
  đ: "d",
  Ð: "D",
  ð: "d",
  ß: "ss",
  ẞ: "SS",
  Ł: "L",
  ł: "l",
  Ø: "O",
  ø: "o",
  Æ: "AE",
  æ: "ae",
  Œ: "OE",
  œ: "oe",
  Þ: "TH",
  þ: "th",
  Ħ: "H",
  ħ: "h",
  ı: "i",
  ĸ: "q",
  Ŋ: "N",
  ŋ: "n",
  Ŧ: "T",
  ŧ: "t",
};
const LATIN_FOLD_PATTERN = new RegExp(`[${Object.keys(LATIN_FOLDS).join("")}]`, "g");

function isAscii(text: string): boolean {
  for (let index = 0; index < text.length; index += 1) {
    if (text.charCodeAt(index) > 0x7f) return false;
  }
  return true;
}

/** Folds accented Latin letters to ASCII ("Zażółć" -> "Zazolc"); other scripts pass through. */
export function foldLatinDiacritics(text: string): string {
  if (isAscii(text)) return text;
  return text
    .replace(LATIN_FOLD_PATTERN, (letter) => LATIN_FOLDS[letter] ?? letter)
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "");
}

/** The folder a new project gets: `My App!` -> `my-app`; nothing usable -> `project`. The app adds `-2`, `-3`. */
export function newProjectFolderName(name: string): string {
  const slug = foldLatinDiacritics(name)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+/, "")
    .slice(0, 64)
    .replace(/-+$/, "");
  if (slug.length === 0) return "project";
  return WINDOWS_RESERVED_NAME.test(slug) ? `${slug}-project` : slug;
}

export function getNewProjectPathPreview(newProjectsRoot: string, name: string): string {
  return getCloneDestinationPath(newProjectsRoot, newProjectFolderName(name));
}

/** `/Users/a/x` -> `~/x` under `home`, for paths shown to the user. */
export function tildePath(path: string, home: string): string {
  const base = normalizeProjectPathForDispatch(home);
  if (base.length <= 1) return path;
  if (path === base) return "~";
  return path.startsWith(`${base}/`) ? `~${path.slice(base.length)}` : path;
}

// ---------------------------------------------------------------------------------------------------------------
// Clone progress

const CLONE_STAGE_LABELS: Record<CloneStage, string> = {
  connecting: msg("Connecting"),
  counting: msg("Counting objects"),
  receiving: msg("Receiving objects"),
  resolving: msg("Resolving deltas"),
  checkout: msg("Checking out files"),
};

export function cloneProgressSummary(
  snapshot: Pick<CloneSnapshot, "stage" | "percent" | "detail" | "stalled">,
  t: Translate,
) {
  const parts = [t(CLONE_STAGE_LABELS[snapshot.stage])];
  if (snapshot.percent !== null) parts.push(`${snapshot.percent}%`);
  // The detail carries git's last transfer speed, which a stall makes a lie.
  if (snapshot.stalled) parts.push(t("Stalled"));
  else if (snapshot.detail) parts.push(snapshot.detail);
  return parts.join(" · ");
}

export function cloneDisplayName(snapshot: Pick<CloneSnapshot, "repository" | "path">): string {
  if (snapshot.repository) return snapshot.repository;
  const separator = /^(?:[a-zA-Z]:|\\\\)/.test(snapshot.path) ? /[/\\]/ : "/";
  const segments = snapshot.path.split(separator).filter((segment) => segment.length > 0);
  return segments.at(-1) ?? snapshot.path;
}

/** Why a session in this project cannot start yet, or null. */
export function cloneSendBlockReason(snapshot: Pick<CloneSnapshot, "phase"> | null | undefined): string | null {
  if (!snapshot || snapshot.phase === "done") return null;
  return snapshot.phase === "running" ? msg("Cloning repository") : msg("Repository not cloned");
}

// ---------------------------------------------------------------------------------------------------------------
// The Sources rows

export type SourceId = "new" | "folder" | RemoteSource;

export type SourceItem = {
  id: SourceId;
  title: string;
  description: string;
  searchTerms: readonly string[];
  disabled: boolean;
  /** Why the row is off and what fixes it, shown in the Setup Required tooltip. */
  hint: string | null;
};

export type GithubReadiness = { ready: boolean; hint: string | null };

export const SETUP_FALLBACK_HINT = msg("Open Settings -> Source control & issues to configure this provider.");

/** New project, Local folder, Git URL, then GitHub repository; GitHub is off until `gh` is installed and signed in. */
export function sourceItems(github: GithubReadiness | null, settings?: Offers): SourceItem[] {
  const ready = github?.ready ?? false;
  const hint =
    github === null
      ? translate("Provider status unavailable. Open Source Control settings and rescan.")
      : github.hint && translate(github.hint);
  return [
    {
      id: "new",
      title: translate("New project"),
      description: translate("Start a new Git repository from a name"),
      searchTerms: ["new project", "create", "empty", "repository", "git init"],
      disabled: false,
      hint: null,
    },
    {
      id: "folder",
      title: translate("Local folder"),
      description: translate("Browse a folder on disk"),
      searchTerms: ["local", "folder", "directory", "browse"],
      disabled: false,
      hint: null,
    },
    {
      id: "url",
      title: translate("Git URL"),
      description: translate("Clone from a remote URL"),
      searchTerms: ["clone", "remote", "repository", "repo", "git", "Git URL"],
      disabled: false,
      hint: null,
    },
    ...cloneHosts(settings).map(([id, label, host]): SourceItem =>
      id === "github"
        ? {
            id: "github",
            title: translate("{host} repository", { host: label }),
            description: translate("Clone GitHub owner/repo"),
            searchTerms: ready
              ? ["clone", "remote", "repository", "repo", "git", "GitHub"]
              : ["clone", "remote", "repository", "repo", "git", "GitHub", "setup required"],
            disabled: !ready,
            hint: ready ? null : (hint ?? translate(SETUP_FALLBACK_HINT)),
          }
        : {
            id,
            title: translate("{host} repository", { host: label }),
            description: translate("Clone from {host}", { host }),
            searchTerms: ["clone", "git", label, host],
            disabled: false,
            hint: null,
          },
    ),
  ];
}

function foldQuery(text: string): string {
  return foldLatinDiacritics(text).toLowerCase().replace(/\s+/g, " ").trim();
}

/**
 * Rows whose title or keywords hold every typed word, best first: a title word that starts with the query, then a
 * title holding it, then a keyword. An empty query keeps every row in order.
 */
export function filterSourceItems(items: readonly SourceItem[], query: string): SourceItem[] {
  const folded = foldQuery(query);
  if (folded.length === 0) return [...items];
  const words = folded.split(" ");
  const ranked: Array<{ item: SourceItem; rank: number; index: number }> = [];
  items.forEach((item, index) => {
    const title = foldQuery(item.title);
    const haystack = [title, ...item.searchTerms.map(foldQuery)];
    if (!words.every((word) => haystack.some((field) => field.includes(word)))) return;
    const titleWords = title.split(" ");
    const rank = words.every((word) => titleWords.some((titleWord) => titleWord.startsWith(word)))
      ? 0
      : words.every((word) => title.includes(word))
        ? 1
        : 2;
    ranked.push({ item, rank, index });
  });
  return ranked.sort((left, right) => left.rank - right.rank || left.index - right.index).map((entry) => entry.item);
}

/** The next enabled row from `current` by `delta` (wrapping), or the first enabled row when none is highlighted. */
export function moveHighlight<Row extends { disabled?: boolean }>(
  rows: readonly Row[],
  current: number | null,
  delta: 1 | -1,
): number | null {
  const enabled = rows.map((row, index) => (row.disabled ? -1 : index)).filter((index) => index >= 0);
  if (enabled.length === 0) return null;
  if (current === null || !enabled.includes(current)) return delta === 1 ? enabled[0]! : enabled.at(-1)!;
  const position = enabled.indexOf(current);
  return enabled[(position + delta + enabled.length) % enabled.length]!;
}

/** The file manager the footer action names: Finder, Explorer or Files. */
export function fileManagerName(platform: string): string {
  if (/mac|darwin/i.test(platform)) return "Finder";
  if (isWindowsPlatform(platform)) return "Explorer";
  return "Files";
}

export function isMacPlatform(platform: string): boolean {
  return /mac|darwin|iphone|ipad/i.test(platform);
}

/** The Windows picker needs the root of an installed distribution, not an arbitrary UNC host. */
export function wslPickerRoot(platform: string, distros: readonly { name: string; default: boolean }[]): string | null {
  if (!isWindowsPlatform(platform)) return null;
  const name = (distros.find((d) => d.default) ?? distros[0])?.name;
  if (!name || name !== name.trim() || name === "." || name === ".." || /[\\/:*?"<>|]/.test(name)) return null;
  return "\\\\wsl.localhost\\" + name + "\\";
}
