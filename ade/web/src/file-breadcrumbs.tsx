// Where an open file is, after T3 Code's `FileBreadcrumbs.tsx`. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "@rokartur/ui/menu";
import { cn } from "cn";
import { useLayoutEffect, useMemo, useRef, useState } from "react";
import { breadcrumbs, folderContents, parentFolder, type Crumb } from "./file-explorer";
import { FileGlyph } from "./file-glyph";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { Tip } from "./tooltip";

type Props = {
  project: string;
  path: string;
  /** Every path of the checkout, folders ending in `/`; undefined until it is read. */
  paths: readonly string[] | undefined;
  /** Shows a folder, "" for the checkout itself. */
  onFolder: (folder: string) => void;
  onOpen: (path: string) => void;
};

/** The bar over an open file: a line of the panel, a header of its own in a dialog. */
export const fileToolbar = (inDialog: boolean) =>
  cn(
    "flex min-w-0 flex-none items-center gap-2 px-3 text-xs",
    inDialog ? "h-10 border-b border-border/60" : "mb-3 h-7",
  );

const CRUMB = "block max-w-40 truncate rounded-sm px-0.5";

export function FileBreadcrumbs(props: Props) {
  const { project, path, onFolder } = props;
  const t = useTranslation();
  const crumbs = breadcrumbs(project, path);
  const strip = useRef<HTMLElement>(null);
  // The strip fades where it goes on.
  const fade = () => {
    const { scrollLeft, scrollWidth, clientWidth, style } = strip.current!;
    style.setProperty("--before", scrollLeft > 0 ? "1" : "0");
    style.setProperty("--after", scrollLeft + clientWidth < scrollWidth - 1 ? "1" : "0");
  };
  useLayoutEffect(() => {
    const element = strip.current!;
    const toEnd = () => {
      element.scrollLeft = element.scrollWidth;
      fade();
    };
    const size = new ResizeObserver(toEnd);
    size.observe(element);
    toEnd();
    return () => size.disconnect();
  }, [path]);
  return (
    <nav ref={strip} aria-label={t("File path")} onScroll={fade} className="file-crumbs min-w-0 flex-1">
      <ol className="flex h-full w-max items-center text-xs">
        {crumbs.map((crumb, index) => {
          const last = index === crumbs.length - 1;
          return (
            <li key={crumb.path || "project"} className="flex flex-none items-center">
              <Tip label={crumb.path || project} side="bottom">
                {last ? (
                  <span aria-current="page" className={cn(CRUMB, "font-medium text-foreground")}>
                    {crumb.label}
                  </span>
                ) : (
                  <button
                    type="button"
                    onClick={() => onFolder(crumb.path)}
                    className={cn(CRUMB, "text-muted hover:bg-hover hover:text-foreground")}
                  >
                    {crumb.label}
                  </button>
                )}
              </Tip>
              {!last && <FolderMenu {...props} crumb={crumb} />}
            </li>
          );
        })}
      </ol>
    </nav>
  );
}

/** What a folder of the path holds; a folder in it opens in the same menu. */
function FolderMenu({ crumb, project, path, paths, onOpen }: Props & { crumb: Crumb }) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const [folder, setFolder] = useState(crumb.path);
  const rows = useMemo(() => (open && paths ? folderContents(paths, folder) : undefined), [open, paths, folder]);
  const parent = folder === crumb.path ? undefined : parentFolder(folder);
  return (
    <Menu
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (next) setFolder(crumb.path);
      }}
    >
      <MenuTrigger
        aria-label={t("Browse {folder}", { folder: crumb.label })}
        className="mx-0.5 flex h-5 w-4 flex-none items-center justify-center rounded-sm text-muted/60 hover:bg-hover hover:text-foreground aria-expanded:bg-selected aria-expanded:text-foreground"
      >
        <Icon name="chevron-right" className="size-3.5" />
      </MenuTrigger>
      <MenuContent
        className="max-w-80"
        onKeyDown={(event) => {
          if (event.key !== "ArrowLeft" || parent === undefined) return;
          event.preventDefault();
          event.stopPropagation();
          setFolder(parent);
        }}
      >
        {parent !== undefined && (
          <>
            <MenuItem closeOnSelect={false} onSelect={() => setFolder(parent)}>
              <Icon name="arrow-left" className="size-4 text-muted" />
              <span className="truncate">
                {t("Back to {parent}", { parent: parent.split("/").filter(Boolean).at(-1) ?? project })}
              </span>
            </MenuItem>
            <MenuSeparator />
          </>
        )}
        {!rows && (
          <MenuItem disabled>
            <Icon name="loader-circle" className="size-4 animate-spin motion-reduce:animate-none" />
            {t("Loading folder…")}
          </MenuItem>
        )}
        {rows?.length === 0 && <MenuItem disabled>{t("This folder is empty.")}</MenuItem>}
        <MenuRadioGroup value={path} onValueChange={(next: string) => onOpen(next)}>
          {rows?.map(({ id, label, children }) =>
            children ? (
              <MenuItem key={id} closeOnSelect={false} onSelect={() => setFolder(id)}>
                <Icon name="folder" className="size-4 text-muted" />
                <span className="min-w-0 flex-1 truncate">{label}</span>
                <Icon name="chevron-right" className="size-3.5 text-muted" />
              </MenuItem>
            ) : (
              <MenuRadioItem key={id} value={id} closeOnSelect aria-current={id === path ? "page" : undefined}>
                <FileGlyph name={label} />
                <span className="truncate">{label}</span>
              </MenuRadioItem>
            ),
          )}
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
}
