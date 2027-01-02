// A plan the agent proposes, as T3 Code's `ProposedPlanCard.tsx` draws it. Copyright (c) 2026 T3 Tools Inc. MIT license
// in public/licenses/t3-code-MIT.txt.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { invoke } from "@tauri-apps/api/core";
import { cn } from "cn";
import { useEffect, useMemo, useState } from "react";
import { notify } from "./add-project-toasts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { planFile, readPlan } from "./plan-text";
import { TranscriptMarkdown, type MarkdownOptions } from "./transcript-markdown";
import { MoreChevron } from "./work-row";

type Props = { plan: string; session: string; cwd?: string; markdown: MarkdownOptions };

export function PlanCard({ plan, session, cwd, markdown }: Props) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const { title, body, preview } = useMemo(() => readPlan(plan), [plan]);
  const folded = preview !== null && !open;
  return (
    <section className="mx-1 my-1 rounded-surface border border-border/80 bg-(--surface-raised)/70 p-4 sm:p-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex min-w-0 items-center gap-2">
          <Badge size="sm">{t("Plan")}</Badge>
          <h3 className="truncate text-sm font-medium text-foreground">{title ?? t("Proposed plan")}</h3>
        </div>
        <PlanActions plan={plan} file={planFile(title)} session={session} cwd={cwd} />
      </div>
      <div className="mt-4">
        <div className={cn("relative", folded && "max-h-104 overflow-hidden")}>
          <div data-cite-source="" className="transcript-markdown">
            <TranscriptMarkdown text={folded ? preview : body} options={markdown} />
          </div>
          {folded && (
            <div className="pointer-events-none absolute inset-x-0 bottom-0 h-24 bg-linear-to-t from-(--surface-raised)/95 via-(--surface-raised)/80 to-transparent" />
          )}
        </div>
        {preview !== null && (
          <div className="mt-4 flex justify-center">
            <Button size="sm" variant="secondary" aria-expanded={open} onClick={() => setOpen(!open)}>
              {t(open ? "Collapse plan" : "Expand plan")}
              <MoreChevron open={open} />
            </Button>
          </div>
        )}
      </div>
    </section>
  );
}

function PlanActions({ plan, file, session, cwd }: { plan: string; file: string; session: string; cwd?: string }) {
  const t = useTranslation();
  const [copied, setCopied] = useState(false);
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);
  const text = `${plan.trimEnd()}\n`;
  const failed = (title: string) => (error: unknown) => notify({ type: "error", title, description: String(error) });
  return (
    <>
      <Menu>
        <MenuTrigger
          render={
            <Button size="sm" variant="secondary" className="size-6 min-h-6! px-0" aria-label={t("Plan actions")} />
          }
        >
          <Icon name="ellipsis" className="size-4" />
        </MenuTrigger>
        <MenuContent align="end">
          <MenuItem
            onSelect={() =>
              void navigator.clipboard.writeText(text).then(() => setCopied(true), failed(t("Could not copy plan")))
            }
          >
            {t(copied ? "Copied!" : "Copy to clipboard")}
          </MenuItem>
          <MenuItem
            onSelect={() =>
              void invoke<string | null>("save_text_file", { name: file, text }).catch(failed(t("Could not save plan")))
            }
          >
            {t("Download as markdown")}
          </MenuItem>
          <MenuItem disabled={!cwd} onSelect={() => setSaving(true)}>
            {t("Save to workspace")}
          </MenuItem>
        </MenuContent>
      </Menu>
      {cwd && saving && (
        <SaveDialog text={text} file={file} session={session} cwd={cwd} onClose={() => setSaving(false)} />
      )}
    </>
  );
}

function SaveDialog({
  text,
  file,
  session,
  cwd,
  onClose,
}: {
  text: string;
  file: string;
  session: string;
  cwd: string;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [path, setPath] = useState(file);
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    try {
      // `expected: null` makes the host refuse a path that has a file already.
      await invoke("write_text_file", { id: session, path: path.trim(), expected: null, text, revision: null });
      notify({ type: "success", title: t("Plan saved to workspace"), description: path.trim() });
      onClose();
    } catch (error) {
      notify({ type: "error", title: t("Could not save plan"), description: String(error) });
      setBusy(false);
    }
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogPopup className="w-[min(92vw,36rem)]">
        <DialogHeader
          title={t("Save plan to workspace")}
          description={t("Enter a path relative to {root}.", { root: cwd })}
        />
        <DialogBody>
          <form
            className="flex flex-col gap-4"
            onSubmit={(event) => {
              event.preventDefault();
              if (path.trim() && !busy) void save();
            }}
          >
            <Input
              label={t("Workspace path")}
              autoFocus
              spellCheck={false}
              value={path}
              placeholder={file}
              disabled={busy}
              onChange={(event) => setPath(event.target.value)}
            />
            <div className="flex justify-end gap-2">
              <Button size="sm" variant="secondary" disabled={busy} onClick={onClose}>
                {t("Cancel")}
              </Button>
              <Button type="submit" size="sm" variant="primary" disabled={busy || !path.trim()}>
                {t(busy ? "Saving..." : "Save")}
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
