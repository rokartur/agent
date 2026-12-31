import { Button } from "@rokartur/ui/button";
import type { ReviewFile } from "@rokartur/ui/diff-review";
import { cn } from "cn";
import { useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import type { DiffBlock } from "./diff-large-model";
import { GlyphButton, SmallButton } from "./forge-panel-parts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import type { DiffScope, FileStatusEntry, HunkAction } from "./review-ipc";
import { plural, type ParsedGitFile } from "./review-model";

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
          <summary
            className="flex min-w-0 list-none items-center gap-1 rounded-sm px-1 py-1 text-secondary"
            title={name}
          >
            <Icon name="chevron-right" className="size-3 flex-none in-[details[open]>summary]:rotate-90" />
            <span className="truncate">{name}</span>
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
  const t = useTranslation();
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
            {t("Cancel")}
          </Button>
          <Button variant="danger" size="sm" disabled={busy} onClick={onConfirmDiscard}>
            {t("Confirm")}
          </Button>
        </div>
      )}
    </div>
  );
}

const STATUS: Record<ReviewFile["status"], [IconName, string]> = {
  added: ["file-plus", "text-success"],
  deleted: ["file-minus", "text-danger"],
  renamed: ["file-symlink", "text-accent"],
  modified: ["diff", "text-muted"],
};

type FileActionStripProps = {
  path: string;
  scope: DiffScope;
  fileStatus?: FileStatusEntry;
  parsedFile?: ParsedGitFile;
  agentLines?: number[];
  busy: boolean;
  onStageFile: (path: string, staged: boolean) => void;
  onApplyHunk: (patch: string, action: HunkAction) => void;
  block: DiffBlock;
  onToggle: () => void;
};

/** The head of a file with what is said and done of it, and over each of its changes what Git can do with that one. */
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
  const t = useTranslation();
  const [copied, setCopied] = useState(false);
  const [confirmDiscardHunk, setConfirmDiscardHunk] = useState<number | null>(null);

  const canStageWhole =
    !fileStatus?.conflicted && (scope.kind === "unstaged" || scope.kind === "uncommitted" || scope.kind === "branch");
  const canUnstageWhole = !fileStatus?.conflicted && (scope.kind === "staged" || scope.kind === "uncommitted");
  const canStageHunk = scope.kind === "unstaged" && !fileStatus?.untracked && !parsedFile?.binary;
  const canUnstageHunk = scope.kind === "staged" && !parsedFile?.binary;
  const canDiscardHunk = scope.kind === "unstaged" && !fileStatus?.untracked && !parsedFile?.binary;
  const allHunks = parsedFile?.hunks ?? [];
  const hunk = block.showHunkActions && (canStageHunk || canUnstageHunk) ? allHunks[block.hunkIndex] : undefined;

  const copyPath = async () => {
    try {
      await navigator.clipboard.writeText(path);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // Clipboard may be unavailable in headless contexts.
    }
  };

  const { file, expanded } = block;
  const slash = path.lastIndexOf("/") + 1;
  return (
    <>
      {block.first && (
        <div
          data-testid={`review-file-actions-${path}`}
          className="flex h-8 items-center gap-1.5 bg-background pr-3 pl-2 text-xs"
        >
          <button
            type="button"
            aria-expanded={expanded}
            aria-label={`${expanded ? "Collapse" : "Expand"} ${path}`}
            onClick={onToggle}
            className="flex size-5 flex-none items-center justify-center rounded-md text-muted hover:bg-surface-muted"
          >
            <Icon name="chevron-right" className={cn("size-3.5 transition-transform", expanded && "rotate-90")} />
          </button>
          <span className="flex min-w-0 items-center gap-2">
            <Icon name={STATUS[file.status][0]} className={cn("size-4 flex-none", STATUS[file.status][1])} />
            <span className="flex min-w-0" title={path}>
              <span className="truncate">{path.slice(0, slash)}</span>
              <span className="max-w-full flex-none truncate">{path.slice(slash)}</span>
              {file.oldPath && <span className="ml-2 truncate text-muted">from {file.oldPath}</span>}
            </span>
          </span>
          <GlyphButton
            icon={copied ? "check" : "copy"}
            label={`Copy path ${path}`}
            title={copied ? t("Copied") : t("Copy path")}
            onClick={() => void copyPath()}
            className="size-5 min-h-5 text-muted"
          />
          {fileStatus?.conflicted && (
            <span className="flex-none rounded bg-danger/15 px-1.5 py-0.5 text-[11px] font-medium text-danger">
              Conflicted
            </span>
          )}
          {fileStatus?.staged && fileStatus.unstaged && (
            <span className="flex-none rounded bg-surface-muted px-1.5 py-0.5 text-[11px] text-secondary">
              Partially staged
            </span>
          )}
          {agentLines && agentLines.length > 0 && (
            <span
              data-testid={`agent-attribution-${path}`}
              className="flex-none rounded bg-surface-muted px-1.5 py-0.5 text-[11px] text-secondary"
              title={`Agent-authored lines: ${agentLines.join(", ")}`}
            >
              Agent: {plural(agentLines.length, "line")}
            </span>
          )}
          <span className="flex-1" />
          {canStageWhole && (fileStatus?.unstaged || fileStatus?.untracked) && (
            <SmallButton icon="plus" disabled={busy} onClick={() => onStageFile(path, true)} className="flex-none">
              Stage file
            </SmallButton>
          )}
          {canUnstageWhole && fileStatus?.staged && (
            <SmallButton icon="minus" disabled={busy} onClick={() => onStageFile(path, false)} className="flex-none">
              Unstage file
            </SmallButton>
          )}
          {file.binary ? (
            <span className="flex-none text-muted">Binary</span>
          ) : (
            <span className="flex flex-none gap-1 font-mono text-[11px] tabular-nums">
              <span className="text-success">+{file.added.toLocaleString()}</span>
              <span className="text-danger">−{file.removed.toLocaleString()}</span>
            </span>
          )}
        </div>
      )}
      {hunk && (
        <div role="group" aria-label={`Hunk actions for ${path}`} className="flex px-3 py-1 text-xs">
          <span className="inline-flex items-center gap-0.5 rounded border border-border bg-background px-1 py-0.5">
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
                    {t("Confirm")}
                  </button>
                  <button
                    type="button"
                    onClick={() => setConfirmDiscardHunk(null)}
                    className="rounded px-1 py-0.5 text-[11px] text-secondary hover:bg-surface-muted"
                  >
                    {t("Cancel")}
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
                  {t("Discard")}
                </button>
              ))}
          </span>
        </div>
      )}
    </>
  );
}
