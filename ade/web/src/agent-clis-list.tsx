import { Button } from "@rokartur/ui/button";
import { Switch } from "@rokartur/ui/switch";
import { isOffered, manualText, sourceText, type AgentCli } from "./agent-clis";
import { useTranslation } from "./internationalization";
import { PanelText } from "./panel-text";
import { formatChecked } from "./providers";

/** Every agent's CLI with its version, who installed it, when it was last checked, and its updates. */
export function AgentCliList({
  rows,
  automatic,
  skip,
  disabled,
  onUpdate,
  onAutomatic,
}: {
  rows: readonly AgentCli[];
  automatic: boolean;
  skip: readonly string[];
  disabled: boolean;
  onUpdate: (row: AgentCli) => void;
  onAutomatic: (id: string, on: boolean) => void;
}) {
  const t = useTranslation();
  return (
    <ul aria-label={t("Agent CLIs")} className="flex flex-col gap-3">
      {rows.map((row) => {
        const manual = manualText(row, t);
        return (
          <li key={row.id} className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
            <div className="min-w-0 flex-1 basis-56">
              <p className="break-words">
                {row.name || row.package} <span className="tabular-nums">{row.current || t("version unknown")}</span>
                {isOffered(row) && <span className="tabular-nums"> → {row.latest}</span>}
              </p>
              <p className="text-xs text-secondary">
                {sourceText(row.source, t)}
                {row.checked > 0 && ` · ${formatChecked(row.checked, Date.now())}`}
              </p>
              {manual && (
                <p className="break-words text-xs text-secondary">
                  <PanelText text={manual} session="" />
                </p>
              )}
              {row.error && (
                <p role="alert" className="break-words text-xs">
                  <PanelText text={row.error} session="" />
                </p>
              )}
            </div>
            {row.updated && <span role="status">{t("Updated")}</span>}
            {isOffered(row) && (
              <Button size="sm" variant="secondary" disabled={disabled} onClick={() => onUpdate(row)}>
                {t("Update now")}
              </Button>
            )}
            {automatic && row.installs && (
              <Switch
                aria-label={t("Update {name} automatically", { name: row.name || row.package })}
                checked={!skip.includes(row.id)}
                disabled={disabled}
                onCheckedChange={(on) => onAutomatic(row.id, !!on)}
              />
            )}
          </li>
        );
      })}
    </ul>
  );
}
