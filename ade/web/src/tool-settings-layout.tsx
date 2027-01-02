// The parts Settings → Tools and Maintenance draw their rows with, over the settings page's own section and row.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useState, type ReactNode } from "react";
import { DialogFooter } from "./dialog-footer";
import { useTranslation } from "./internationalization";
import { SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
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
  return (
    <SettingsSection id={id} title={title} description={description} headerAction={action}>
      <SettingsGroup>{children}</SettingsGroup>
    </SettingsSection>
  );
}

export function ToolRow({
  title,
  description,
  status,
  control,
  children,
  label,
}: {
  title: ReactNode;
  description?: ReactNode;
  status?: ReactNode;
  control?: ReactNode;
  children?: ReactNode;
  /** The row's accessible name when the title is not plain text. */
  label?: string;
}) {
  return (
    <div role={label ? "group" : undefined} aria-label={label}>
      <SettingsRow
        title={<span className="flex flex-wrap items-center gap-1.5 [overflow-wrap:anywhere]">{title}</span>}
        description={description}
        status={status}
        control={control}
      >
        {children}
      </SettingsRow>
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
      <DialogPopup>
        <DialogHeader title={title} description={description} />
        <DialogBody>
          <div className="flex flex-col gap-3">
            {children}
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={onClose} disabled={working}>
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
            </DialogFooter>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
