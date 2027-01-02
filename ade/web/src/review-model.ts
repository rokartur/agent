import { normalizeFile, parsePatch, type DiffComment, type DiffFile, type DiffStatus } from "@rokartur/ui/diff-review";
import { translate } from "./internationalization";
import type {
  CheckoutInfo,
  CommitMode,
  CommitSummary,
  DiffScope,
  EvalBuilderMode,
  EvalBuilderRequest,
  FileStatusEntry,
  ReviewMode,
  ReviewSnapshot,
} from "./review-ipc";

export type ParsedGitHunk = {
  index: number;
  header: string;
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  added: number;
  removed: number;
  /** Standalone unified diff patch containing only this hunk, ready for `git apply`. */
  hunkPatch: string;
};

export type ParsedGitFile = {
  path: string;
  oldPath?: string;
  status: DiffStatus;
  binary: boolean;
  header: string;
  hunks: ParsedGitHunk[];
};

export type DiffSearchMatch = {
  filePath: string;
  hunkIndex: number;
  rowIndex: number;
  lineNumber: number | null;
  offset?: number;
  side: "old" | "new";
  text: string;
};

export type CommitConfirmationRequirement = {
  reason: "protected_branch" | "detached_head" | "commit_all_with_untracked";
  title: string;
  description: string;
  confirmLabel: string;
};

/**
 * Splits a multi-file `git diff` strictly at unprefixed `diff --git ` boundaries so content lines that resemble
 * patch headers (such as SQL `-- ` / `--- ` comments or Markdown rules) never break a file or corrupt line anchors.
 */
export function parseGitPatch(patch: string): DiffFile[] {
  if (!patch.trim()) return [];
  const sections = splitDiffGitSections(patch);
  return sections.flatMap((section) => {
    const boundary = section.indexOf("\n@@ ");
    if (boundary < 0) return parsePatch(section);
    const files = parsePatch(section.slice(0, boundary));
    const hunks = section.slice(boundary + 1);
    return files.map((file) => ({ ...file, patch: hunks }));
  });
}

function splitDiffGitSections(patch: string): string[] {
  const lines = patch.split("\n");
  const sections: string[] = [];
  let current: string[] = [];
  for (const line of lines) {
    if (line.startsWith("diff --git ") && current.length > 0) {
      sections.push(current.join("\n"));
      current = [line];
    } else {
      current.push(line);
    }
  }
  if (current.length > 0) sections.push(current.join("\n"));
  return sections.filter((section) => section.trim().length > 0);
}

const HUNK_RE = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/;

/** Parses a git unified diff into per-file metadata plus standalone git-applicable patches for every hunk. */
export function parseGitPatchWithHunks(patch: string): ParsedGitFile[] {
  if (!patch.trim()) return [];
  const files: ParsedGitFile[] = [];

  for (const section of splitDiffGitSections(patch)) {
    const lines = section.split("\n");
    const headerLines: string[] = [];
    let oldPath: string | undefined;
    let path = "";
    let status: DiffStatus = "modified";
    let binary = false;
    let hunkStartIdx = -1;

    for (let i = 0; i < lines.length; i++) {
      const line = lines[i]!;
      if (HUNK_RE.test(line)) {
        hunkStartIdx = i;
        break;
      }
      headerLines.push(line);
      const gitMatch = /^diff --git a\/(.+) b\/(.+)$/.exec(line);
      if (gitMatch) {
        oldPath = gitMatch[1] !== gitMatch[2] ? gitMatch[1] : undefined;
        path = gitMatch[2]!;
      } else if (line.startsWith("new file mode ")) {
        status = "added";
      } else if (line.startsWith("deleted file mode ")) {
        status = "deleted";
      } else if (line.startsWith("rename from ")) {
        oldPath = line.slice(12);
        status = "renamed";
      } else if (line.startsWith("rename to ")) {
        path = line.slice(10);
        status = "renamed";
      } else if (line.startsWith("Binary files ") || line === "GIT binary patch") {
        binary = true;
      } else if (line.startsWith("+++ ") && line !== "+++ /dev/null") {
        path = line.slice(4).replace(/^b\//, "");
      } else if (line.startsWith("--- ") && line !== "--- /dev/null" && !path) {
        path = line.slice(4).replace(/^a\//, "");
      }
    }

    if (!path) continue;
    const header = `${headerLines.join("\n")}\n`;
    const hunks: ParsedGitHunk[] = [];

    if (hunkStartIdx >= 0 && !binary) {
      let currentHeader = "";
      let coords: [number, number, number, number] = [0, 0, 0, 0];
      let bodyLines: string[] = [];
      let added = 0;
      let removed = 0;

      const flush = () => {
        if (!currentHeader) return;
        // Drop a single trailing empty line introduced by final '\n' split.
        while (bodyLines.length > 0 && bodyLines.at(-1) === "") {
          bodyLines.pop();
        }
        const hunkBody = `${currentHeader}\n${bodyLines.join("\n")}\n`;
        const [oldStart, oldLines, newStart, newLines] = coords;
        hunks.push({
          index: hunks.length,
          header: currentHeader,
          oldStart,
          oldLines,
          newStart,
          newLines,
          added,
          removed,
          hunkPatch: `${header}${hunkBody}`,
        });
        currentHeader = "";
        bodyLines = [];
        added = 0;
        removed = 0;
      };

      for (let i = hunkStartIdx; i < lines.length; i++) {
        const line = lines[i]!;
        const match = HUNK_RE.exec(line);
        if (match) {
          flush();
          currentHeader = line;
          coords = [
            Number(match[1]),
            match[2] !== undefined ? Number(match[2]) : 1,
            Number(match[3]),
            match[4] !== undefined ? Number(match[4]) : 1,
          ];
        } else if (currentHeader) {
          if (line.startsWith("+")) added += 1;
          else if (line.startsWith("-")) removed += 1;
          bodyLines.push(line);
        }
      }
      flush();
    }

    files.push({ path, oldPath, status, binary, header, hunks });
  }

  return files;
}

/** Matches T3 Code's test-file heuristic for the "Hide test files" toggle. */
export function isTestFile(path: string): boolean {
  const normalized = path.replaceAll("\\", "/").toLowerCase();
  const base = normalized.split("/").at(-1) ?? normalized;
  return (
    normalized.includes("/__tests__/") ||
    normalized.startsWith("__tests__/") ||
    normalized.includes("/tests/") ||
    normalized.startsWith("tests/") ||
    normalized.includes("/e2e/") ||
    normalized.startsWith("e2e/") ||
    /\.(test|spec|e2e)\.[a-z0-9]+$/i.test(base) ||
    /_test\.[a-z0-9]+$/i.test(base)
  );
}

/** Stable storage key isolating line comments per mode, scope, checkout, base ref, turn, or commit. */
export function scopeKey(mode: ReviewMode, scope: DiffScope, checkout: string | null): string {
  const ck = checkout ?? "";
  switch (scope.kind) {
    case "turn":
      return `${mode}:turn:${scope.turn_index ?? "latest"}:${ck}`;
    case "session":
      return `${mode}:session:${ck}`;
    case "unstaged":
      return `${mode}:unstaged:${ck}`;
    case "staged":
      return `${mode}:staged:${ck}`;
    case "uncommitted":
      return `${mode}:uncommitted:${ck}`;
    case "branch":
      return `${mode}:branch:${scope.against ?? ""}:${ck}`;
    case "commit":
      return `${mode}:commit:${scope.sha}:${ck}`;
  }
}

/** Default scope when switching between `/changes` and `/git`. */
export function defaultScopeForMode(mode: ReviewMode): DiffScope {
  return mode === "changes" ? { kind: "turn", turn_index: null } : { kind: "uncommitted" };
}

const KEPT_SCOPES = ["branch", "uncommitted", "unstaged", "staged"] as const;

/** The scope a new diff opens on: the kind chosen last, or all the changes of the branch. */
export function chosenScope(kind: string | null): DiffScope {
  if (kind === "turn") return { kind, turn_index: null };
  if (kind === "session") return { kind };
  const kept = KEPT_SCOPES.find((each) => each === kind);
  return !kept || kept === "branch" ? { kind: "branch", against: null } : { kind: kept };
}

/** Changes of the agent and those of Git are read in different ways. */
export const modeOf = (scope: DiffScope): ReviewMode =>
  scope.kind === "turn" || scope.kind === "session" ? "changes" : "git";

export const sameScope = (a: DiffScope, b: DiffScope) => scopeKey("git", a, null) === scopeKey("git", b, null);

export function scopeName(scope: DiffScope, commits: CommitSummary[]): string {
  switch (scope.kind) {
    case "turn":
      return scope.turn_index == null
        ? translate("Latest turn")
        : translate("Turn {number}", { number: scope.turn_index + 1 });
    case "session":
      return translate("This thread");
    case "unstaged":
      return translate("Unstaged");
    case "staged":
      return translate("Staged");
    case "uncommitted":
      return translate("Uncommitted");
    case "branch":
      return translate("Changes");
    case "commit":
      return commits.find(({ sha }) => sha === scope.sha)?.subject ?? translate("Commit");
  }
}

/** "name (branch) [worktree] · 3", as a checkout is listed. */
export function checkoutName(checkout: CheckoutInfo) {
  const branch = checkout.detached ? "detached" : checkout.branch || "HEAD";
  const linked = checkout.linked ? " [worktree]" : "";
  const count = checkout.changed_count > 0 ? ` · ${checkout.changed_count}` : "";
  return `${checkout.repo_name} (${branch})${linked}${count}`;
}

/** What cannot be seen in the diff itself. */
export function snapshotNotes(snapshot: Pick<ReviewSnapshot, "detached" | "conflicts" | "truncated" | "omitted">) {
  const notes: string[] = [];
  const conflicts = snapshot.conflicts.length;
  if (snapshot.detached) notes.push(translate("Detached HEAD."));
  if (conflicts) {
    notes.push(translate(conflicts === 1 ? "1 file conflicted." : "{count} files conflicted.", { count: conflicts }));
  }
  if (snapshot.truncated) {
    notes.push(translate("This preview exceeds the size limit. Changes shown are incomplete."));
  }
  if (snapshot.omitted > 0) {
    notes.push(
      translate(snapshot.omitted === 1 ? "1 untracked file left out." : "{count} untracked files left out.", {
        count: snapshot.omitted.toLocaleString(),
      }),
    );
  }
  return notes.join(" ");
}

/** Relocates draft line comments when a refreshed diff shifts line numbers while preserving excerpt text. */
export function relocateComments(comments: DiffComment[], files: DiffFile[]): DiffComment[] {
  if (comments.length === 0 || files.length === 0) return comments;
  const normalizedByPath = new Map(files.map((file) => [file.path, normalizeFile(file)]));

  return comments.map((comment) => {
    const file = normalizedByPath.get(comment.path);
    if (!file) return comment;
    const excerptLines = comment.excerpt
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter((line) => line.length > 0);
    if (excerptLines.length === 0) return comment;

    const side = comment.side;
    const candidates: { line: number; text: string }[] = [];
    for (const hunk of file.hunks) {
      for (const row of hunk.rows) {
        const lineNum = side === "old" ? row.old : row.new;
        if (lineNum !== undefined) candidates.push({ line: lineNum, text: row.text.trim() });
      }
    }
    if (candidates.length === 0) return comment;

    // Check if current line range still matches the excerpt.
    const inPlace = candidates.filter((c) => c.line >= comment.lines.start && c.line <= comment.lines.end);
    if (
      inPlace.length >= excerptLines.length &&
      excerptLines.every((expected, idx) => inPlace[idx]?.text === expected)
    ) {
      return comment;
    }

    // Search for the nearest contiguous match of `excerptLines`.
    let bestStart: number | null = null;
    let bestDistance = Number.POSITIVE_INFINITY;
    for (let i = 0; i + excerptLines.length <= candidates.length; i++) {
      let matched = true;
      for (let j = 0; j < excerptLines.length; j++) {
        if (candidates[i + j]!.text !== excerptLines[j]) {
          matched = false;
          break;
        }
      }
      if (!matched) continue;
      const startLine = candidates[i]!.line;
      const dist = Math.abs(startLine - comment.lines.start);
      if (dist < bestDistance) {
        bestDistance = dist;
        bestStart = i;
      }
    }
    if (bestStart === null) return comment;
    const newStart = candidates[bestStart]!.line;
    const newEnd = candidates[bestStart + excerptLines.length - 1]!.line;
    if (newStart === comment.lines.start && newEnd === comment.lines.end) return comment;
    return {
      ...comment,
      lines: { start: newStart, end: newEnd },
    };
  });
}

export function summarizeFiles(files: FileStatusEntry[]) {
  let staged = 0;
  let unstaged = 0;
  let untracked = 0;
  let conflicted = 0;
  for (const file of files) {
    if (file.staged) staged += 1;
    if (file.unstaged) unstaged += 1;
    if (file.untracked) untracked += 1;
    if (file.conflicted) conflicted += 1;
  }
  return { staged, unstaged, untracked, conflicted, total: files.length };
}

/** Determines whether committing requires an explicit confirmation dialog before executing `git commit`. */
export function needsCommitConfirmation(
  snapshot: Pick<ReviewSnapshot, "branch" | "detached" | "protected_branch" | "files">,
  mode: CommitMode,
): CommitConfirmationRequirement | null {
  if (snapshot.detached) {
    return {
      reason: "detached_head",
      title: translate("Commit on detached HEAD?"),
      description: translate(
        "You are not on a branch. This commit will not advance any branch until you create or check out one.",
      ),
      confirmLabel: translate("Commit on detached HEAD"),
    };
  }
  if (snapshot.protected_branch && snapshot.branch) {
    const { branch } = snapshot;
    return {
      reason: "protected_branch",
      title: translate("Commit directly to {branch}?", { branch }),
      description: translate(
        "{branch} is a protected default branch. Confirm that you want to create this commit directly on {branch}.",
        { branch },
      ),
      confirmLabel: translate("Commit to {branch}", { branch }),
    };
  }
  if (mode.kind === "all") {
    const untrackedCount = snapshot.files.filter((file) => file.untracked).length;
    if (untrackedCount > 0) {
      return {
        reason: "commit_all_with_untracked",
        title: translate("Commit all changes including untracked files?"),
        description: translate(
          "Commit all will stage and commit {count} changed file(s), including {untracked} untracked file(s).",
          { count: snapshot.files.length, untracked: untrackedCount },
        ),
        confirmLabel: translate("Stage & commit all"),
      };
    }
  }
  return null;
}

/** Builds the callback payload for `/eval-builder` or `/eval-builder reviewer`. */
export function buildEvalBuilderRequest(input: {
  mode: EvalBuilderMode;
  sessionId: string;
  cwd: string;
  snapshot: ReviewSnapshot;
  changedPaths: string[];
  commentCount: number;
}): EvalBuilderRequest {
  const args =
    input.mode === "reviewer"
      ? "reviewer"
      : input.snapshot.base_ref && input.snapshot.base_ref !== "INDEX"
        ? `focus on ${input.snapshot.base_ref}`
        : "";
  const command = args ? `/eval-builder ${args}` : "/eval-builder";
  return {
    mode: input.mode,
    command,
    args,
    sessionId: input.sessionId,
    cwd: input.snapshot.checkout_path || input.cwd,
    branch: input.snapshot.branch,
    reviewMode: input.snapshot.mode,
    scope: input.snapshot.scope,
    baseRef: input.snapshot.base_ref,
    changedPaths: input.changedPaths,
    commentCount: input.commentCount,
  };
}

/** Case-insensitive search across all parsed diff files and hunks for Find-in-Diff (`mod+f`). */
export function findDiffMatches(files: DiffFile[], query: string): DiffSearchMatch[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return [];
  const matches: DiffSearchMatch[] = [];
  for (const file of files) {
    const normalized = normalizeFile(file);
    for (let hunkIndex = 0; hunkIndex < normalized.hunks.length; hunkIndex++) {
      const hunk = normalized.hunks[hunkIndex]!;
      for (let rowIndex = 0; rowIndex < hunk.rows.length; rowIndex++) {
        const row = hunk.rows[rowIndex]!;
        const lower = row.text.toLowerCase();
        for (let offset = lower.indexOf(needle); offset >= 0; offset = lower.indexOf(needle, offset + needle.length)) {
          matches.push({
            offset,
            filePath: file.path,
            hunkIndex,
            rowIndex,
            lineNumber: row.new ?? row.old ?? null,
            side: row.kind === "remove" ? "old" : "new",
            text: row.text,
          });
        }
      }
    }
  }
  return matches;
}
