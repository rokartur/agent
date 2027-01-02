import type { ReviewFile } from "@rokartur/ui/diff-review";
import { cn } from "cn";
import { useMemo, type ReactNode } from "react";
import { flushSync } from "react-dom";
import { CHEVRON } from "./diff-file-header";
import { fileTree, folderPaths, type TreeFolder } from "./diff-file-tree-model";
import { GlyphButton } from "./forge-panel-parts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { ease, ms, play } from "./motion";

const NAME: Record<ReviewFile["status"], string> = {
  added: "text-(--diff-add-text)",
  deleted: "text-(--diff-remove-text)",
  renamed: "text-(--diff-modified)",
  modified: "text-(--diff-modified)",
};

/** The head over a tree of changed files: how many there are, and the button that folds all their folders. */
export function FilesHeader({
  files,
  closed,
  onClosed,
}: {
  files: readonly { path: string }[];
  closed: ReadonlySet<string>;
  onClosed: (closed: ReadonlySet<string>) => void;
}) {
  const t = useTranslation();
  const folders = useMemo(() => folderPaths(fileTree(files)), [files]);
  const open = !folders.some((path) => closed.has(path));
  return (
    <div className="mb-3 flex h-7 flex-none items-center gap-1 px-2 text-xs text-muted">
      <span className="px-1 font-medium text-foreground">{t("Files")}</span>
      <span className="ml-auto tabular-nums">{files.length}</span>
      {folders.length > 0 && (
        <GlyphButton
          icon={open ? "chevrons-down-up" : "chevrons-up-down"}
          label={t(open ? "Collapse all folders" : "Expand all folders")}
          onClick={() => onClosed(new Set(open ? folders : []))}
        />
      )}
    </div>
  );
}

type FoldersProps<File> = {
  closed: ReadonlySet<string>;
  onClosed: (closed: ReadonlySet<string>) => void;
  /** One file, indented by its depth. */
  children: (file: File, indent: number) => ReactNode;
};

const indentOf = (depth: number) => 8 + depth * 12;

export function FolderTree<File extends { path: string }>({
  files,
  ...props
}: FoldersProps<File> & { files: readonly File[] }) {
  const tree = useMemo(() => fileTree(files), [files]);
  return <Folder folder={tree} depth={0} {...props} />;
}

function Folder<File extends { path: string }>({
  folder,
  depth,
  closed,
  onClosed,
  children,
}: FoldersProps<File> & { folder: TreeFolder<File>; depth: number }) {
  return (
    <>
      {folder.folders.map((each) => {
        const open = !closed.has(each.path);
        return (
          <div key={each.path}>
            <button
              type="button"
              aria-expanded={open}
              title={each.path}
              onClick={(event) => {
                const folder = event.currentTarget.parentElement!;
                const next = new Set(closed);
                if (open) next.add(each.path);
                else next.delete(each.path);
                flushSync(() => onClosed(next));
                if (!open)
                  play(folder.lastElementChild!, [{ opacity: 0 }, {}], { duration: ms.fast, ease: ease.enter });
              }}
              style={{ paddingInlineStart: indentOf(depth) }}
              className="flex h-6 w-full min-w-0 items-center gap-1.5 rounded-md pe-2 text-start text-xs text-muted hover:bg-foreground/4 hover:text-foreground"
            >
              <Icon name="chevron-right" className={cn("size-3.5 flex-none", CHEVRON, open && "rotate-90")} />
              <span className="truncate">{each.name}</span>
            </button>
            {open && (
              <div>
                <Folder folder={each} depth={depth + 1} closed={closed} onClosed={onClosed}>
                  {children}
                </Folder>
              </div>
            )}
          </div>
        );
      })}
      {folder.files.map((file) => children(file, indentOf(depth)))}
    </>
  );
}

/** The plain tree of what a diff changes. */
export function DiffFileTree({
  files,
  active,
  onSelect,
  ...folds
}: {
  files: readonly ReviewFile[];
  active: string | null;
  onSelect: (file: ReviewFile) => void;
  closed: ReadonlySet<string>;
  onClosed: (closed: ReadonlySet<string>) => void;
}) {
  return (
    <FolderTree files={files} {...folds}>
      {(file, indent) => (
        <button
          key={file.id}
          type="button"
          aria-current={file.id === active ? "true" : undefined}
          title={file.path}
          onClick={() => onSelect(file)}
          style={{ paddingInlineStart: indent + 20 }}
          className="flex h-6 w-full min-w-0 items-center rounded-md pe-2 text-start text-xs hover:bg-foreground/4 aria-[current=true]:bg-foreground/6"
        >
          <span className={cn("truncate", NAME[file.status])}>{file.path.slice(file.path.lastIndexOf("/") + 1)}</span>
        </button>
      )}
    </FolderTree>
  );
}
