import type { ReviewFile } from "@rokartur/ui/diff-review";
import { cn } from "cn";
import { useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import { notify } from "./add-project-toasts";
import { DiffStat } from "./diff-stat";
import { GlyphButton } from "./forge-panel-parts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

const STATUS: Record<ReviewFile["status"], [IconName, string]> = {
  added: ["square-plus", "text-(--diff-add)"],
  deleted: ["square-minus", "text-(--diff-remove)"],
  renamed: ["square-arrow-right", "text-(--diff-modified)"],
  modified: ["square-dot", "text-(--diff-modified)"],
};

/** The 32 px row of a file over its lines: what changed in it, and what `children` add on its right. */
export function DiffFileHeader({
  file,
  expanded,
  onToggle,
  title = file.path,
  marks,
  tools,
  children,
}: {
  file: ReviewFile;
  expanded: boolean;
  onToggle: () => void;
  title?: string;
  marks?: ReactNode;
  /** Shown while the pointer or the keyboard is on the row. */
  tools?: ReactNode;
  children?: ReactNode;
}) {
  const t = useTranslation();
  const [copied, setCopied] = useState(false);
  const { path, oldPath } = file;
  const slash = path.lastIndexOf("/") + 1;
  const copyPath = async () => {
    try {
      await navigator.clipboard.writeText(path);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch (error) {
      notify({ type: "error", title: t("Could not copy the path."), description: String(error) });
    }
  };
  return (
    <div
      data-testid={`review-file-actions-${path}`}
      className="group/file flex h-8 items-center gap-1.5 bg-background pr-3 pl-2 text-xs hover:shadow-[inset_3px_0_color-mix(in_srgb,var(--foreground)_24%,transparent)]"
    >
      <button
        type="button"
        aria-expanded={expanded}
        aria-label={`${t(expanded ? "Collapse diff" : "Expand diff")}: ${path}`}
        title={t(expanded ? "Collapse diff" : "Expand diff")}
        onClick={onToggle}
        className="-ms-0.5 me-0.5 flex size-5 flex-none items-center justify-center rounded-md text-muted hover:bg-surface-muted"
      >
        <Icon name="chevron-right" className={cn("size-4", CHEVRON, expanded && "rotate-90")} />
      </button>
      <span className="flex min-w-0 items-center gap-2">
        <Icon name={STATUS[file.status][0]} className={cn("size-4 flex-none", STATUS[file.status][1])} />
        <span className="flex min-w-0" title={title}>
          {oldPath && <span className="mr-1.5 truncate text-muted">{oldPath} →</span>}
          <span className="truncate">{path.slice(0, slash)}</span>
          <span className="max-w-full flex-none truncate">{path.slice(slash)}</span>
        </span>
      </span>
      <GlyphButton
        icon={copied ? "check" : "copy"}
        label={`${t("Copy path")} ${path}`}
        title={copied ? t("Copied") : t("Copy path")}
        onClick={() => void copyPath()}
        className={HOVER_TOOL}
      />
      {marks}
      <span className="flex-1" />
      {tools}
      {file.binary ? (
        <span className="flex-none text-muted">{t("Binary")}</span>
      ) : (
        <DiffStat added={file.added} removed={file.removed} columns />
      )}
      {children}
    </div>
  );
}

/** The turn of the chevron of what opens and closes. */
export const CHEVRON = "transition-[rotate] duration-(--duration-standard) ease-spring";

export const HOVER_TOOL =
  "size-5 min-h-5! text-muted opacity-0 transition-opacity duration-(--duration-fast) group-hover/file:opacity-100 focus-visible:opacity-100 aria-expanded:opacity-100 pointer-coarse:opacity-100";
