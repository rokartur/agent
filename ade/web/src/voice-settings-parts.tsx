// The parts the lists of the Voice page share: a labelled choice, and a local model with what can be done with it.
import { Button } from "@rokartur/ui/button";
import {
  SelectControl,
  SelectDescription,
  SelectLabel,
  SelectPopup,
  SelectRoot,
  SelectTrigger,
} from "@rokartur/ui/select";
import { useTranslation } from "./internationalization";
import {
  actionLabel,
  meter,
  modelLanguages,
  modelSize,
  type Choice,
  type ModelAction,
  type ModelRow,
} from "./voice-settings-model";

export function Choose({
  label,
  description,
  choices,
  value,
  onChange,
}: {
  label: string;
  description?: string;
  choices: Choice[];
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <SelectRoot label={label} description={description} options={choices} value={value} onValueChange={onChange}>
      <SelectLabel />
      <SelectControl>
        <SelectTrigger />
        <SelectPopup />
      </SelectControl>
      <SelectDescription />
    </SelectRoot>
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
  const { model } = row;
  const languages = modelLanguages(model);
  const size = modelSize(model.bytes);
  return (
    <li
      aria-label={model.name}
      tabIndex={-1}
      className="flex flex-col gap-1 rounded-md px-2 py-1.5 transition-colors duration-(--duration-fast) hover:bg-hover focus:bg-selected"
    >
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <span className="min-w-44 flex-1 font-mono text-xs">{model.name}</span>
        {languages && (
          <span className="text-xs text-secondary" title={languages.all}>
            {t(...languages.short)}
          </span>
        )}
        {model.license && <span className="text-xs text-secondary">{model.license}</span>}
        {model.known && model.speed > 0 && (
          <span
            role="img"
            aria-label={`Speed ${model.speed} of 5, accuracy ${model.accuracy} of 5`}
            className="text-xs whitespace-nowrap text-secondary"
          >
            speed {meter(model.speed)} accuracy {meter(model.accuracy)}
          </span>
        )}
        {size && <span className="w-16 text-right text-xs text-secondary tabular-nums">{size}</span>}
        {row.status && (
          <span data-model-state={model.state} className="text-xs font-medium whitespace-nowrap">
            {t(row.status)}
          </span>
        )}
        {row.actions.map((action) => (
          <Button
            key={action}
            size="sm"
            variant={action === "use" || action === "download" || action === "resume" ? "secondary" : "ghost"}
            aria-label={`${t(actionLabel(action, confirming))} ${model.name}`}
            onClick={() => onAction(action)}
          >
            {t(actionLabel(action, confirming))}
          </Button>
        ))}
      </div>
      {note && <p className="text-xs text-secondary">{note}</p>}
      {model.problem && (
        <p role="alert" className="text-xs break-words text-danger">
          {model.problem}
        </p>
      )}
    </li>
  );
}
