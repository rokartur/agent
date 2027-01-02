// The parts the lists of the Voice page share: a titled run of rows under Advanced, and a local model with what can be
// done with it. Adapted from T3 Code, AdvancedGroup and ModelCard in
// apps/web/src/components/settings/VoiceSettingsPanel.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import type { ReactNode } from "react";
import type { IconName } from "../icons";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { SettingsTooltip } from "./settings-layout";
import { modelLanguages, modelSize, percent, type ModelAction, type ModelRow } from "./voice-settings-model";

export function AdvancedGroup({ id, title, children }: { id?: string; title: string; children: ReactNode }) {
  return (
    <div id={id} role="group" aria-label={title} tabIndex={-1} className="settings-subgroup">
      <h3 className="settings-subgroup-title">{title}</h3>
      <div className="settings-subgroup-rows">{children}</div>
    </div>
  );
}

export function IconAction({
  icon,
  label,
  outline,
  disabled,
  onClick,
}: {
  icon: IconName;
  label: string;
  outline?: boolean;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <SettingsTooltip label={label}>
      <Button
        size="sm"
        variant={outline ? "secondary" : "ghost"}
        className="w-7 shrink-0 px-0"
        aria-label={label}
        disabled={disabled}
        onClick={onClick}
      >
        <Icon name={icon} className="size-4" />
      </Button>
    </SettingsTooltip>
  );
}

export function ModelLine({
  row,
  note,
  confirming,
  onAction,
}: {
  row: ModelRow;
  /** What to know before fetching it. */
  note?: string;
  /** Its Delete was pressed once: the next press deletes. */
  confirming: boolean;
  onAction: (action: ModelAction) => void;
}) {
  const t = useTranslation();
  const { model, actions } = row;
  const languages = modelLanguages(model);
  const facts = [
    model.known && model.accuracy > 0 && t("Accuracy {mark} of 5", { mark: model.accuracy }),
    model.known && model.speed > 0 && t("Speed {mark} of 5", { mark: model.speed }),
    languages && t(...languages.short),
    model.license,
    modelSize(model.bytes),
  ].filter((fact) => typeof fact === "string" && fact);
  return (
    <li aria-label={model.name} tabIndex={-1} className="voice-model">
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="text-sm leading-5 font-medium break-all">{model.name}</span>
          {model.translates && (
            <span className="voice-model-badge" title={t("Can write English text from speech in another language.")}>
              {t("Translate")}
            </span>
          )}
        </div>
        {note && <p className="text-xs leading-normal text-muted mt-0.5">{note}</p>}
        <p
          className="text-xs leading-normal text-muted mt-1 flex flex-wrap gap-x-3 gap-y-1 tabular-nums"
          title={languages?.all}
        >
          {facts.map((fact, index) => (
            <span key={index}>{fact}</span>
          ))}
        </p>
        {model.state === "downloading" && (
          <div
            role="progressbar"
            aria-label={t("{name} download progress", { name: model.name })}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={percent(model)}
            className="voice-model-progress"
          >
            <div style={{ width: `${percent(model)}%` }} />
          </div>
        )}
        {row.status && (
          <p data-model-state={model.state} className="text-xs leading-normal text-muted mt-1">
            {t(...row.status)}
          </p>
        )}
        {model.problem && (
          <p role="alert" className="mt-1 text-xs break-words text-danger">
            {model.problem}
          </p>
        )}
      </div>
      <div className="flex max-w-full shrink-0 flex-wrap items-center gap-1.5">
        {row.inUse && model.state === "installed" && (
          <Button size="sm" variant="secondary" disabled>
            <Icon name="check" className="size-4" />
            {t("Selected")}
          </Button>
        )}
        <ModelActions name={model.name} actions={actions} confirming={confirming} onAction={onAction} />
      </div>
    </li>
  );
}

/** The buttons of a model: use it, fetch it, stop fetching it, delete it. */
export function ModelActions({
  name,
  actions,
  confirming,
  onAction,
}: {
  name: string;
  actions: readonly ModelAction[];
  confirming: boolean;
  onAction: (action: ModelAction) => void;
}) {
  const t = useTranslation();
  const resumes = actions.includes("resume");
  const deleteLabel = confirming ? t("Delete {name} for good", { name }) : t("Delete {name}", { name });
  return (
    <>
      {actions.includes("use") && (
        <Button size="sm" variant="secondary" aria-label={t("Use {name}", { name })} onClick={() => onAction("use")}>
          {t("Use model")}
        </Button>
      )}
      {(resumes || actions.includes("download")) && (
        <Button
          size="sm"
          variant="secondary"
          aria-label={resumes ? t("Resume {name}", { name }) : t("Download {name}", { name })}
          onClick={() => onAction(resumes ? "resume" : "download")}
        >
          <Icon name="download" className="size-4" />
          {resumes ? t("Resume") : t("Download")}
        </Button>
      )}
      {actions.includes("cancel") && (
        <IconAction
          icon="close"
          outline
          label={t("Cancel {name} download", { name })}
          onClick={() => onAction("cancel")}
        />
      )}
      {actions.includes("delete") && (
        // One button in both states: two would take the focus with them when they change places.
        <SettingsTooltip label={deleteLabel}>
          <Button
            size="sm"
            variant={confirming ? "danger" : "secondary"}
            className={confirming ? undefined : "w-7 shrink-0 px-0"}
            aria-label={deleteLabel}
            onClick={() => onAction("delete")}
          >
            {confirming ? t("Delete for good?") : <Icon name="delete" className="size-4" />}
          </Button>
        </SettingsTooltip>
      )}
    </>
  );
}
