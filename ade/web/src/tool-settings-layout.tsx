// The pieces Settings → Tools is laid out with, in T3's settings geometry: a readable column, a section title of 16px
// over a rounded group of rows, each row its title and description beside its control.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { cn } from "cn";
import { useId, useState, type ReactNode } from "react";
import { useTranslation } from "./internationalization";
import type { Tone } from "./tool-settings-model";

export function ToolSection({
  id,
  title,
  description,
  action,
  children,
}: {
  id: string;
  title: string;
  description?: ReactNode;
  action?: ReactNode;
  children: ReactNode;
}) {
  const headingId = useId();
  return (
    <section id={id} aria-labelledby={headingId} className="tool-settings-section">
      <div className="tool-settings-section-head">
        <h2 id={headingId}>{title}</h2>
        {action && <div className="tool-settings-section-action">{action}</div>}
        {description && <p className="tool-settings-section-description">{description}</p>}
      </div>
      <div className="tool-settings-group">{children}</div>
    </section>
  );
}

export function ToolRow({
  title,
  description,
  status,
  control,
  children,
  className,
  label,
}: {
  title: ReactNode;
  description?: ReactNode;
  status?: ReactNode;
  control?: ReactNode;
  children?: ReactNode;
  className?: string;
  /** The row's accessible name when the title is not plain text. */
  label?: string;
}) {
  const titleId = useId();
  return (
    <div
      role="group"
      aria-labelledby={label ? undefined : titleId}
      aria-label={label}
      className={cn("tool-settings-row", className)}
    >
      <div className="tool-settings-row-main">
        <div className="tool-settings-row-text">
          <h3 id={titleId}>{title}</h3>
          {description && <p>{description}</p>}
          {status && <div className="tool-settings-row-status">{status}</div>}
        </div>
        {control && <div className="tool-settings-row-control">{control}</div>}
      </div>
      {children}
    </div>
  );
}

export function StateBadge({ label, tone, detail }: { label: string; tone: Tone; detail?: string }) {
  return (
    <Badge tone={tone} size="sm" title={detail}>
      {label}
    </Badge>
  );
}

/** A quiet line inside a group, for an empty list or a note that belongs to the rows. */
export function GroupNote({ children, tone = "neutral" }: { children: ReactNode; tone?: "neutral" | "warning" }) {
  return (
    <p className="tool-settings-note" data-tone={tone}>
      {children}
    </p>
  );
}

export function Mono({ children }: { children: ReactNode }) {
  return <code className="tool-settings-mono">{children}</code>;
}

/** Asks before a change that is hard to take back; `confirm` resolves false to keep the dialog open. */
export function ConfirmDialog({
  title,
  description,
  confirmLabel,
  danger = false,
  children,
  onConfirm,
  onClose,
}: {
  title: string;
  description?: string;
  confirmLabel: string;
  danger?: boolean;
  children?: ReactNode;
  onConfirm: () => Promise<boolean>;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [working, setWorking] = useState(false);
  const confirm = async () => {
    setWorking(true);
    const done = await onConfirm();
    setWorking(false);
    if (done) onClose();
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !working && onClose()}>
      <DialogPopup className="w-[min(96vw,32rem)]">
        <DialogHeader title={title} description={description} />
        <DialogBody>
          <div className="flex flex-col gap-3">
            {children}
            <div className="flex justify-end gap-2 pt-1">
              <Button type="button" variant="ghost" onClick={onClose} disabled={working}>
                {t("Cancel")}
              </Button>
              <Button
                type="button"
                variant={danger ? "danger" : "primary"}
                loading={working}
                onClick={() => void confirm()}
              >
                {confirmLabel}
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
