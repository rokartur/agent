import { Button } from "@rokartur/ui/button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { cn } from "cn";
import { useState } from "react";
import { DiffFileHeader, HOVER_TOOL } from "./diff-file-header";
import { FolderTree } from "./diff-file-tree";
import { DiffStat } from "./diff-stat";
import type { DiffBlock } from "./diff-large-model";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import type { DiffScope, FileStatusEntry, HunkAction } from "./review-ipc";
import type { ParsedGitFile } from "./review-model";

type GitSidebarProps = {
  filtered: boolean;
  files: FileStatusEntry[];
  busy: boolean;
  onSelectFile: (path: string) => void;
  onStageFile: (path: string, staged: boolean) => void;
  onStageAll: (staged: boolean) => void;
  onDiscardFile: (path: string, untracked: boolean) => void;
  closed: ReadonlySet<string>;
  onClosed: (closed: ReadonlySet<string>) => void;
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
  ...folds
}: GitSidebarProps) {
  const t = useTranslation();
  const [confirmDiscardPath, setConfirmDiscardPath] = useState<string | null>(null);
  const stagedFiles = files.filter((file) => file.staged);
  const unstagedFiles = files.filter((file) => file.unstaged || file.untracked || file.conflicted);

  return (
    <div className="flex flex-col gap-2 text-xs" data-testid="review-git-sidebar">
      {!filtered && files.length > 0 && (
        <div className="flex items-center gap-1 px-1">
          <Button
            variant="ghost"
            size="xs"
            disabled={busy || unstagedFiles.length === 0}
            onClick={() => onStageAll(true)}
          >
            {t("Stage all")}
          </Button>
          <Button
            variant="ghost"
            size="xs"
            disabled={busy || stagedFiles.length === 0}
            onClick={() => onStageAll(false)}
          >
            {t("Unstage all")}
          </Button>
        </div>
      )}

      {stagedFiles.length > 0 && (
        <section aria-label={t("Staged files")} className="flex flex-col gap-0.5">
          <div className="flex items-center justify-between px-1 py-0.5 text-2xs font-medium text-muted">
            <span>{t("Staged")}</span>
            <span>{stagedFiles.length}</span>
          </div>
          <FolderTree files={stagedFiles} {...folds}>
            {(file, indent) => (
              <FileRow
                key={`staged:${file.path}`}
                indent={indent}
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
          </FolderTree>
        </section>
      )}

      {unstagedFiles.length > 0 && (
        <section aria-label={t("Unstaged files")} className="flex flex-col gap-0.5">
          <div className="flex items-center justify-between px-1 py-0.5 text-2xs font-medium text-muted">
            <span>{t("Unstaged")}</span>
            <span>{unstagedFiles.length}</span>
          </div>
          <FolderTree files={unstagedFiles} {...folds}>
            {(file, indent) => (
              <FileRow
                key={`unstaged:${file.path}`}
                indent={indent}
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
          </FolderTree>
        </section>
      )}

      {files.length === 0 && (
        <p className="px-2 py-3 text-secondary">
          {t(filtered ? "All changed files are hidden." : "Working tree is clean.")}
        </p>
      )}
    </div>
  );
}

const NAME: Record<string, string> = {
  "?": "text-(--diff-add-text)",
  A: "text-(--diff-add-text)",
  D: "text-(--diff-remove-text)",
  U: "font-medium text-danger",
};

function FileRow({
  indent,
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
  indent: number;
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
  const status = file.conflicted ? "U" : file.untracked ? "?" : checked ? file.index_status : file.worktree_status;
  const name = NAME[status.trim()] ?? "text-(--diff-modified)";

  return (
    <div className="group flex flex-col rounded-md pe-2 hover:bg-foreground/4" style={{ paddingInlineStart: indent }}>
      <div className="flex h-6 items-center gap-1.5">
        <input
          type="checkbox"
          aria-label={t(checked ? "Unstage {path}" : "Stage {path}", { path: file.path })}
          checked={checked}
          disabled={busy || file.conflicted}
          onChange={onToggleStage}
          className="shrink-0"
        />
        <button
          type="button"
          onClick={onSelect}
          title={file.path}
          aria-label={file.path}
          className={cn("min-w-0 flex-1 truncate text-left", name)}
        >
          {file.path.split("/").at(-1)}
        </button>
        {(additions > 0 || deletions > 0) && <DiffStat added={additions} removed={deletions} className="text-[10px]" />}
        {onRequestDiscard && !file.conflicted && !confirmingDiscard && (
          <Button
            variant="ghost"
            size="icon-2xs"
            disabled={busy}
            aria-label={t("Discard {path}", { path: file.path })}
            title={t(file.untracked ? "Delete untracked file" : "Discard unstaged changes")}
            onClick={onRequestDiscard}
            className="-my-0.5 flex-none opacity-0 group-hover:opacity-100 hover:text-danger focus:opacity-100 not-group-hover:disabled:opacity-0"
          >
            <Icon name="undo-2" className="size-3" />
          </Button>
        )}
      </div>
      {confirmingDiscard && onConfirmDiscard && onCancelDiscard && (
        <div className="mt-1 flex items-center justify-end gap-1 pl-5">
          <span className="mr-auto text-2xs text-danger">
            {t(file.untracked ? "Delete file?" : "Discard changes?")}
          </span>
          <Button variant="ghost" size="sm" onClick={onCancelDiscard}>
            {t("Cancel")}
          </Button>
          <Button variant="danger-solid" size="xs" disabled={busy} onClick={onConfirmDiscard}>
            {t("Confirm")}
          </Button>
        </div>
      )}
    </div>
  );
}

type FileActionStripProps = {
  scope: DiffScope;
  fileStatus?: FileStatusEntry;
  parsedFile?: ParsedGitFile;
  agentLines?: number[];
  busy: boolean;
  onStageFile: (path: string, staged: boolean) => void;
  onApplyHunk: (patch: string, action: HunkAction) => void;
  block: DiffBlock;
};

/** The head of a file, with what Git can do with the whole of it in a menu. */
export function ReviewFileHeader({
  scope,
  fileStatus,
  agentLines,
  busy,
  onStageFile,
  block,
  onToggle,
}: Omit<FileActionStripProps, "parsedFile" | "onApplyHunk" | "onStageFile"> & {
  /** Undefined where the repository is only read. */
  onStageFile?: FileActionStripProps["onStageFile"];
  onToggle: () => void;
}) {
  const t = useTranslation();
  const { file, expanded } = block;
  const { path } = file;
  const canStage =
    !fileStatus?.conflicted &&
    (scope.kind === "unstaged" || scope.kind === "uncommitted" || scope.kind === "branch") &&
    (fileStatus?.unstaged || fileStatus?.untracked);
  const canUnstage =
    !fileStatus?.conflicted && (scope.kind === "staged" || scope.kind === "uncommitted") && fileStatus?.staged;
  const title = [
    path,
    fileStatus?.staged && fileStatus.unstaged && t("Partially staged"),
    agentLines?.length &&
      t(agentLines.length === 1 ? "Agent: 1 line" : "Agent: {count} lines", {
        count: agentLines.length.toLocaleString(),
      }),
  ];
  return (
    <DiffFileHeader
      file={file}
      expanded={expanded}
      onToggle={onToggle}
      title={title.filter(Boolean).join("\n")}
      marks={
        fileStatus?.conflicted && (
          <span className="flex-none rounded bg-danger/15 px-1.5 py-0.5 text-[11px] font-medium text-danger">
            {t("Conflicted")}
          </span>
        )
      }
      tools={
        onStageFile &&
        (canStage || canUnstage) && (
          <Menu>
            <MenuTrigger
              aria-label={`${t("File actions")}: ${path}`}
              title={t("File actions")}
              className={cn("flex flex-none items-center justify-center rounded-md hover:bg-surface-muted", HOVER_TOOL)}
            >
              <Icon name="ellipsis" className="size-3.5" />
            </MenuTrigger>
            <MenuContent align="end">
              {canStage && (
                <MenuItem disabled={busy} onSelect={() => onStageFile(path, true)}>
                  <Icon name="plus" className="size-4" />
                  {t("Stage file")}
                </MenuItem>
              )}
              {canUnstage && (
                <MenuItem disabled={busy} onSelect={() => onStageFile(path, false)}>
                  <Icon name="minus" className="size-4" />
                  {t("Unstage file")}
                </MenuItem>
              )}
            </MenuContent>
          </Menu>
        )
      }
    />
  );
}

const HUNK_ACTION = "h-5 rounded px-1.5 text-[11px] hover:bg-surface-muted disabled:opacity-50";

/** What Git can do with one change of a file, at the right end of the line it starts with. */
export function HunkActions({
  scope,
  fileStatus,
  parsedFile,
  busy,
  onApplyHunk,
  block,
}: Omit<FileActionStripProps, "agentLines" | "onStageFile">) {
  const t = useTranslation();
  const [confirming, setConfirming] = useState(false);
  const { path } = block.file;
  const unstaged = scope.kind === "unstaged" && !fileStatus?.untracked;
  if (!block.showHunkActions || parsedFile?.binary || (!unstaged && scope.kind !== "staged")) return null;
  const hunk = parsedFile?.hunks[block.hunkIndex];
  if (!hunk) return null;
  const place = { number: hunk.index + 1, path };
  const button = (action: HunkAction, label: string, title: string) => (
    <button
      type="button"
      disabled={busy}
      aria-label={title}
      onClick={() => onApplyHunk(hunk.hunkPatch, action)}
      className={HUNK_ACTION}
    >
      {label}
    </button>
  );
  return (
    <div
      role="group"
      aria-label={t("Hunk actions for {path}", { path })}
      className={cn(
        "absolute top-0.5 right-3 z-3 flex h-5 rounded bg-surface-raised text-foreground opacity-0 shadow-raised group-hover/block:opacity-100 focus-within:opacity-100 pointer-coarse:opacity-100",
        confirming && "opacity-100",
      )}
    >
      {confirming ? (
        <>
          <button
            type="button"
            disabled={busy}
            aria-label={t("Confirm discard hunk {number} in {path}", place)}
            onClick={() => {
              setConfirming(false);
              onApplyHunk(hunk.hunkPatch, "discard");
            }}
            className="h-5 rounded-sm bg-danger-fill px-1.5 text-[11px] text-white"
          >
            {t("Confirm")}
          </button>
          <button type="button" onClick={() => setConfirming(false)} className={HUNK_ACTION}>
            {t("Cancel")}
          </button>
        </>
      ) : (
        <>
          {unstaged
            ? button("stage", t("Stage"), t("Stage hunk {number} in {path}", place))
            : button("unstage", t("Unstage"), t("Unstage hunk {number} in {path}", place))}
          {unstaged && (
            <button
              type="button"
              disabled={busy}
              aria-label={t("Discard hunk {number} in {path}", place)}
              onClick={() => setConfirming(true)}
              className={cn(HUNK_ACTION, "text-danger")}
            >
              {t("Discard")}
            </button>
          )}
        </>
      )}
    </div>
  );
}
