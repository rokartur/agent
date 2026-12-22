import { Button } from "@rokartur/ui/button";
import { useState, type ReactNode } from "react";
import type { DiffBlock } from "./diff-large-model";
import { Icon } from "./icon";
import type { CheckoutInfo, DiffScope, FileStatusEntry, HunkAction } from "./review-ipc";
import type { ParsedGitFile } from "./review-model";

type CheckoutProps = {
  checkouts: CheckoutInfo[];
  selectedCheckout: string | null;
  onSelectCheckout: (path: string | null) => void;
};

/** Keep checkout selection available even when a narrow or clean diff has no file tree. */
export function ReviewCheckout({ checkouts, selectedCheckout, onSelectCheckout }: CheckoutProps) {
  if (checkouts.length < 2) return null;
  return (
    <select
      aria-label="Repository checkout"
      value={selectedCheckout ?? checkouts.find((c) => c.is_current)?.path ?? ""}
      onChange={(event) => onSelectCheckout(event.target.value || null)}
      className="min-w-0 max-w-52 rounded border border-border bg-background px-2 py-1 text-xs text-foreground"
    >
      {checkouts.map((checkout) => (
        <option key={checkout.path} value={checkout.path}>
          {checkout.repo_name} ({checkout.detached ? "detached" : checkout.branch || "HEAD"})
          {checkout.linked ? " [worktree]" : ""}
          {checkout.changed_count > 0 ? ` · ${checkout.changed_count}` : ""}
        </option>
      ))}
    </select>
  );
}

type GitSidebarProps = {
  filtered: boolean;
  files: FileStatusEntry[];
  busy: boolean;
  onSelectFile: (path: string) => void;
  onStageFile: (path: string, staged: boolean) => void;
  onStageAll: (staged: boolean) => void;
  onDiscardFile: (path: string, untracked: boolean) => void;
};

/** Staged, unstaged, untracked and conflicted files in the selected checkout. */
export function ReviewGitSidebar({
  filtered,
  files,
  busy,
  onSelectFile,
  onStageFile,
  onStageAll,
  onDiscardFile,
}: GitSidebarProps) {
  const [confirmDiscardPath, setConfirmDiscardPath] = useState<string | null>(null);
  const stagedFiles = files.filter((file) => file.staged);
  const unstagedFiles = files.filter((file) => file.unstaged || file.untracked || file.conflicted);

  return (
    <div className="flex flex-col gap-2 text-xs" data-testid="review-git-sidebar">
      {!filtered && files.length > 0 && (
        <div className="flex items-center gap-1 px-1">
          <Button
            variant="ghost"
            size="sm"
            disabled={busy || unstagedFiles.length === 0}
            onClick={() => onStageAll(true)}
          >
            Stage all
          </Button>
          <Button
            variant="ghost"
            size="sm"
            disabled={busy || stagedFiles.length === 0}
            onClick={() => onStageAll(false)}
          >
            Unstage all
          </Button>
        </div>
      )}

      {stagedFiles.length > 0 && (
        <section aria-label="Staged files" className="flex flex-col gap-0.5">
          <div className="flex items-center justify-between px-1 py-0.5 text-[11px] font-medium text-secondary">
            <span>Staged</span>
            <span>{stagedFiles.length}</span>
          </div>
          <FileTree files={stagedFiles}>
            {(file) => (
              <FileRow
                key={`staged:${file.path}`}
                file={file}
                checked
                additions={file.staged_additions}
                deletions={file.staged_deletions}
                busy={busy}
                confirmingDiscard={false}
                onSelect={() => onSelectFile(file.path)}
                onToggleStage={() => onStageFile(file.path, false)}
                onRequestDiscard={null}
                onConfirmDiscard={null}
                onCancelDiscard={null}
              />
            )}
          </FileTree>
        </section>
      )}

      {unstagedFiles.length > 0 && (
        <section aria-label="Unstaged files" className="flex flex-col gap-0.5">
          <div className="flex items-center justify-between px-1 py-0.5 text-[11px] font-medium text-secondary">
            <span>Unstaged</span>
            <span>{unstagedFiles.length}</span>
          </div>
          <FileTree files={unstagedFiles}>
            {(file) => (
              <FileRow
                key={`unstaged:${file.path}`}
                file={file}
                checked={false}
                additions={file.unstaged_additions}
                deletions={file.unstaged_deletions}
                busy={busy}
                confirmingDiscard={confirmDiscardPath === file.path}
                onSelect={() => onSelectFile(file.path)}
                onToggleStage={() => onStageFile(file.path, true)}
                onRequestDiscard={() => setConfirmDiscardPath(file.path)}
                onConfirmDiscard={() => {
                  setConfirmDiscardPath(null);
                  onDiscardFile(file.path, file.untracked);
                }}
                onCancelDiscard={() => setConfirmDiscardPath(null)}
              />
            )}
          </FileTree>
        </section>
      )}

      {files.length === 0 && (
        <p className="px-2 py-3 text-secondary">
          {filtered ? "All changed files are hidden." : "Working tree is clean."}
        </p>
      )}
    </div>
  );
}

function FileTree({
  files,
  children,
  depth = 0,
}: {
  files: FileStatusEntry[];
  children: (file: FileStatusEntry) => ReactNode;
  depth?: number;
}) {
  const folders = new Map<string, FileStatusEntry[]>();
  const leaves: FileStatusEntry[] = [];
  for (const file of files) {
    const path = file.path.split("/");
    if (path.length <= depth + 1) {
      leaves.push(file);
      continue;
    }
    const name = path[depth]!;
    if (!folders.has(name)) folders.set(name, []);
    folders.get(name)!.push(file);
  }
  return (
    <>
      {[...folders].map(([name, group]) => (
        <details key={name} open>
          <summary className="cursor-pointer truncate px-1 py-1 text-secondary" title={name}>
            {name}
          </summary>
          <div className="ms-2 border-s border-border ps-1">
            <FileTree files={group} depth={depth + 1}>
              {children}
            </FileTree>
          </div>
        </details>
      ))}
      {leaves.map(children)}
    </>
  );
}

function FileRow({
  file,
  checked,
  additions,
  deletions,
  busy,
  confirmingDiscard,
  onSelect,
  onToggleStage,
  onRequestDiscard,
  onConfirmDiscard,
  onCancelDiscard,
}: {
  file: FileStatusEntry;
  checked: boolean;
  additions: number;
  deletions: number;
  busy: boolean;
  confirmingDiscard: boolean;
  onSelect: () => void;
  onToggleStage: () => void;
  onRequestDiscard: (() => void) | null;
  onConfirmDiscard: (() => void) | null;
  onCancelDiscard: (() => void) | null;
}) {
  const badge = file.conflicted
    ? { text: "U", cls: "text-danger font-semibold" }
    : file.untracked
      ? { text: "?", cls: "text-secondary" }
      : checked
        ? { text: file.index_status.trim() || "M", cls: "text-success" }
        : { text: file.worktree_status.trim() || "M", cls: "text-warning" };

  return (
    <div className="group flex flex-col rounded px-1 py-1 hover:bg-surface-muted">
      <div className="flex items-center gap-1.5">
        <input
          type="checkbox"
          aria-label={checked ? `Unstage ${file.path}` : `Stage ${file.path}`}
          checked={checked}
          disabled={busy || file.conflicted}
          onChange={onToggleStage}
          className="size-3.5 shrink-0 accent-current"
        />
        <span className={`w-3 shrink-0 text-center font-mono text-[11px] ${badge.cls}`}>{badge.text}</span>
        <button
          type="button"
          onClick={onSelect}
          title={file.path}
          aria-label={file.path}
          className="min-w-0 flex-1 truncate text-left text-foreground"
        >
          {file.path.split("/").at(-1)}
        </button>
        {(additions > 0 || deletions > 0) && (
          <span className="shrink-0 font-mono text-[10px] text-secondary">
            {additions > 0 ? `+${additions}` : ""}
            {additions > 0 && deletions > 0 ? " " : ""}
            {deletions > 0 ? `-${deletions}` : ""}
          </span>
        )}
        {onRequestDiscard && !file.conflicted && !confirmingDiscard && (
          <button
            type="button"
            disabled={busy}
            aria-label={`Discard ${file.path}`}
            title={file.untracked ? "Delete untracked file" : "Discard unstaged changes"}
            onClick={onRequestDiscard}
            className="shrink-0 rounded p-0.5 text-muted opacity-0 hover:text-danger group-hover:opacity-100 focus:opacity-100"
          >
            <Icon name="undo-2" className="size-3" />
          </button>
        )}
      </div>
      {confirmingDiscard && onConfirmDiscard && onCancelDiscard && (
        <div className="mt-1 flex items-center justify-end gap-1 pl-5">
          <span className="mr-auto text-[11px] text-danger">
            {file.untracked ? "Delete file?" : "Discard changes?"}
          </span>
          <Button variant="ghost" size="sm" onClick={onCancelDiscard}>
            Cancel
          </Button>
          <Button variant="danger" size="sm" disabled={busy} onClick={onConfirmDiscard}>
            Confirm
          </Button>
        </div>
      )}
    </div>
  );
}

type FileActionStripProps = {
  path: string;
  scope: DiffScope;
  fileStatus?: FileStatusEntry;
  parsedFile?: ParsedGitFile;
  agentLines?: number[];
  busy: boolean;
  onStageFile: (path: string, staged: boolean) => void;
  onApplyHunk: (patch: string, action: HunkAction) => void;
  block?: DiffBlock;
  onToggle?: () => void;
};

/** Per-file and per-hunk control strip rendered directly above each `DiffReviewFile`. */
export function ReviewFileActionsStrip({
  path,
  scope,
  fileStatus,
  parsedFile,
  agentLines,
  busy,
  onStageFile,
  onApplyHunk,
  block,
  onToggle,
}: FileActionStripProps) {
  const [copied, setCopied] = useState(false);
  const [confirmDiscardHunk, setConfirmDiscardHunk] = useState<number | null>(null);

  const canStageWhole =
    !fileStatus?.conflicted && (scope.kind === "unstaged" || scope.kind === "uncommitted" || scope.kind === "branch");
  const canUnstageWhole = !fileStatus?.conflicted && (scope.kind === "staged" || scope.kind === "uncommitted");
  const canStageHunk = scope.kind === "unstaged" && !fileStatus?.untracked && !parsedFile?.binary;
  const canUnstageHunk = scope.kind === "staged" && !parsedFile?.binary;
  const canDiscardHunk = scope.kind === "unstaged" && !fileStatus?.untracked && !parsedFile?.binary;
  const allHunks = parsedFile?.hunks ?? [];
  const hunks = block ? (block.showHunkActions ? allHunks.slice(block.hunkIndex, block.hunkIndex + 1) : []) : allHunks;
  const showFile = !block || block.first;
  if (!showFile && (!hunks.length || !(canStageHunk || canUnstageHunk))) return null;

  const copyPath = async () => {
    try {
      await navigator.clipboard.writeText(path);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // Clipboard may be unavailable in headless contexts.
    }
  };

  return (
    <div
      data-testid={showFile ? `review-file-actions-${path}` : undefined}
      className="flex flex-wrap items-center gap-1.5 border-t border-border bg-surface/60 px-3 py-1.5 text-xs"
    >
      {showFile && (
        <>
          {block && (
            <button
              type="button"
              aria-expanded={block.expanded}
              aria-label={`${block.expanded ? "Collapse" : "Expand"} ${path}`}
              onClick={onToggle}
              className="flex min-w-0 items-center gap-1 rounded px-1 py-0.5 text-left hover:bg-surface-muted"
            >
              <Icon name={block.expanded ? "chevron-down" : "chevron-right"} className="size-3.5 shrink-0" />
              <span className="truncate font-mono text-[11px] font-medium text-foreground">
                {block.file.oldPath && `${block.file.oldPath} → `}
                {path}
              </span>
              {block.file.status === "deleted" && <span>Deleted</span>}
              {!block.file.binary && (
                <>
                  <span className="text-success">+{block.file.added}</span>
                  <span className="text-danger">−{block.file.removed}</span>
                </>
              )}
            </button>
          )}
          {!block && <span className="font-mono text-[11px] font-medium text-foreground">{path}</span>}
          <button
            type="button"
            aria-label={`Copy path ${path}`}
            onClick={() => void copyPath()}
            className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] text-secondary hover:bg-surface-muted hover:text-foreground"
          >
            <Icon name="copy" className="size-3" />
            {copied ? "Copied" : "Copy"}
          </button>

          {fileStatus?.conflicted && (
            <span className="rounded bg-danger/15 px-1.5 py-0.5 text-[11px] font-medium text-danger">Conflicted</span>
          )}
          {fileStatus?.staged && fileStatus.unstaged && (
            <span className="rounded bg-surface-muted px-1.5 py-0.5 text-[11px] text-secondary">Partially staged</span>
          )}
          {agentLines && agentLines.length > 0 && (
            <span
              data-testid={`agent-attribution-${path}`}
              className="rounded bg-surface-muted px-1.5 py-0.5 text-[11px] text-secondary"
              title={`Agent-authored lines: ${agentLines.join(", ")}`}
            >
              Agent: {agentLines.length === 1 ? "1 line" : `${agentLines.length} lines`}
            </span>
          )}

          <span className="flex-1" />

          {canStageWhole && (fileStatus?.unstaged || fileStatus?.untracked) && (
            <Button variant="ghost" size="sm" disabled={busy} onClick={() => onStageFile(path, true)}>
              Stage file
            </Button>
          )}
          {canUnstageWhole && fileStatus?.staged && (
            <Button variant="ghost" size="sm" disabled={busy} onClick={() => onStageFile(path, false)}>
              Unstage file
            </Button>
          )}
        </>
      )}

      {(canStageHunk || canUnstageHunk) && hunks.length > 0 && (
        <div className="flex flex-wrap items-center gap-1" aria-label={`Hunk actions for ${path}`}>
          {hunks.map((hunk) => (
            <span
              key={hunk.index}
              className="inline-flex items-center gap-0.5 rounded border border-border bg-background px-1 py-0.5"
            >
              <span className="px-1 font-mono text-[10px] text-secondary">
                H{hunk.index + 1} (L{hunk.newStart})
              </span>
              {canStageHunk && (
                <button
                  type="button"
                  disabled={busy}
                  aria-label={`Stage hunk ${hunk.index + 1} in ${path}`}
                  onClick={() => onApplyHunk(hunk.hunkPatch, "stage")}
                  className="rounded px-1.5 py-0.5 text-[11px] text-foreground hover:bg-surface-muted disabled:opacity-50"
                >
                  Stage
                </button>
              )}
              {canUnstageHunk && (
                <button
                  type="button"
                  disabled={busy}
                  aria-label={`Unstage hunk ${hunk.index + 1} in ${path}`}
                  onClick={() => onApplyHunk(hunk.hunkPatch, "unstage")}
                  className="rounded px-1.5 py-0.5 text-[11px] text-foreground hover:bg-surface-muted disabled:opacity-50"
                >
                  Unstage
                </button>
              )}
              {canDiscardHunk &&
                (confirmDiscardHunk === hunk.index ? (
                  <>
                    <button
                      type="button"
                      disabled={busy}
                      aria-label={`Confirm discard hunk ${hunk.index + 1} in ${path}`}
                      onClick={() => {
                        setConfirmDiscardHunk(null);
                        onApplyHunk(hunk.hunkPatch, "discard");
                      }}
                      className="rounded bg-danger px-1.5 py-0.5 text-[11px] text-white"
                    >
                      Confirm
                    </button>
                    <button
                      type="button"
                      onClick={() => setConfirmDiscardHunk(null)}
                      className="rounded px-1 py-0.5 text-[11px] text-secondary hover:bg-surface-muted"
                    >
                      Cancel
                    </button>
                  </>
                ) : (
                  <button
                    type="button"
                    disabled={busy}
                    aria-label={`Discard hunk ${hunk.index + 1} in ${path}`}
                    onClick={() => setConfirmDiscardHunk(hunk.index)}
                    className="rounded px-1.5 py-0.5 text-[11px] text-danger hover:bg-danger/10 disabled:opacity-50"
                  >
                    Discard
                  </button>
                ))}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}
