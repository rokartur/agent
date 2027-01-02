// The Changes row of the thread details card: what is compared, the lines added and removed, and on hover how many of
// them are code, tests, mocks, generated files and docs. Ported from T3 Code (GitActionsControl.tsx and
// ChangeBreakdownGrid.tsx at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { cn } from "cn";
import { summarizeChanges, type ChangedFileKind, type LineCount, type Lines } from "./changed-file-kind";
import { Icon } from "./icon";
import { msg, useTranslation, type Translate } from "./internationalization";

type LineCounts = { base: string | null; files: LineCount[] };
const LABELS: Record<ChangedFileKind, string> = {
  code: "Code",
  tests: msg("Tests"),
  mocks: msg("Mocks"),
  generated: msg("Generated"),
  docs: msg("Docs"),
};
const ADDED = "text-success";
const REMOVED = "text-danger";
const full = new Intl.NumberFormat("en-US");
const compact = new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 });
const short = (count: number) => (count >= 100_000 ? compact : full).format(count);
const spoken = ({ additions, deletions }: Lines, t: Translate) =>
  t("{added} additions, {removed} deletions", { added: full.format(additions), removed: full.format(deletions) });

export function useLineCounts(session: string) {
  return useQuery({
    queryKey: ["thread-changes", session],
    queryFn: () => invoke<LineCounts | null>("review_line_counts", { id: session }),
    refetchInterval: 15000,
    staleTime: 5000,
  }).data;
}

export function ThreadChanges({ session, open }: { session: string; open: () => void }) {
  const t = useTranslation();
  const data = useLineCounts(session);
  if (!data) return null;
  const { total, kinds } = summarizeChanges(data.files);
  const base = data.base === null ? t("Uncommitted") : t("vs {base}", { base: data.base });
  const row = (
    <button
      type="button"
      className="thread-action w-full"
      aria-label={[
        `${t("Changes")}, ${base}: ${spoken(total, t)}`,
        ...kinds.map(([kind, lines]) => `${t(LABELS[kind])}: ${spoken(lines, t)}`),
      ].join(". ")}
      onClick={open}
    >
      <Icon name="file-diff" className="size-4 shrink-0 text-muted" />
      <span className="flex min-w-0 flex-1 items-baseline gap-1.5">
        <span className="shrink-0">{t("Changes")}</span>
        <span className="truncate font-normal text-muted">{base}</span>
        <span className="ms-auto flex shrink-0 items-baseline gap-2 ps-2 font-mono tabular-nums">
          <span className={total.additions ? ADDED : "text-muted"}>+{short(total.additions)}</span>
          <span className={total.deletions ? REMOVED : "text-muted"}>−{short(total.deletions)}</span>
        </span>
      </span>
    </button>
  );
  if (!kinds.length) return row;
  return (
    <TooltipRoot>
      <TooltipTrigger>{row}</TooltipTrigger>
      <TooltipContent side="left" className="max-w-80">
        <span className="grid grid-cols-[auto_auto_auto] justify-start gap-x-4 gap-y-1 py-0.5 font-mono tabular-nums">
          {kinds.map(([kind, lines]) => (
            <BreakdownRow key={kind} label={t(LABELS[kind])} lines={lines} />
          ))}
          <span className="col-span-3 border-t border-border" />
          <BreakdownRow label={t("Total")} lines={total} />
        </span>
      </TooltipContent>
    </TooltipRoot>
  );
}

function BreakdownRow({ label, lines }: { label: string; lines: Lines }) {
  return (
    <>
      <span className="font-sans">{label}</span>
      <span className={cn("text-right", ADDED)}>+{full.format(lines.additions)}</span>
      <span className={cn("text-right", REMOVED)}>-{full.format(lines.deletions)}</span>
    </>
  );
}
