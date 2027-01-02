// The models of one provider: which the picker shows, the favorites, their order and the ones added by hand.
// Adapted from T3 Code, apps/web/src/components/settings/ProviderModelsSection.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { useState } from "react";
import { notify } from "./add-project-toasts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { useModelPreferences } from "./model-preferences";
import { providerModels, providerModelsKey, saveProviderModels } from "./provider-models-ipc";
import {
  bulkHide,
  customModelProblem,
  foldModels,
  listModels,
  modelCounts,
  moveModel,
  type ListedModel,
} from "./provider-models-model";
import { Section } from "./provider-section";
import { effortsText, MODEL_SOURCE, type ProviderEntry, type ProviderStatus } from "./providers";
import { ConfirmDialog } from "./tool-settings-layout";

const UNDO_TOAST_MS = 10_000;

const ON_ROW =
  "opacity-0 transition-opacity group-hover/model:opacity-100 group-has-[:focus-visible]/model:opacity-100 pointer-coarse:opacity-100";

export function ProviderModels({
  entry,
  status,
  checking,
  locked,
  onLoadModels,
}: {
  entry: ProviderEntry;
  status: ProviderStatus | undefined;
  checking: boolean;
  /** The policy sets the providers, so no model can be added or removed. */
  locked: boolean;
  onLoadModels: () => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const { pref, starred, save } = useModelPreferences(entry.name, true);
  // Antigravity's models come from its own account only.
  const takesCustom = entry.run !== "terminal" && entry.id !== "antigravity";
  const saved = useQuery({
    queryKey: providerModelsKey(entry.id),
    queryFn: () => providerModels(entry.id),
    enabled: takesCustom,
    retry: false,
  });
  const [filter, setFilter] = useState("");
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<ListedModel["model"] | null>(null);
  const [showAll, setShowAll] = useState(false);
  // A row that was just moved or starred stays on screen even if it lands below the fold.
  const [kept, setKept] = useState<ReadonlySet<string>>(new Set());
  const [held, setHeld] = useState<ReadonlyMap<string, boolean>>(new Map());

  const reported = status?.models ?? [];
  const customModels = saved.data?.customModels ?? [];
  const list = listModels(
    {
      models: reported,
      customModels,
      names: saved.data?.names ?? {},
      hidden: pref.hidden,
      favorites: starred,
      order: pref.order,
    },
    held,
    filter,
  );
  const folded = foldModels(list.shown, kept);
  const visible = showAll ? list.shown : folded;
  const bulk = bulkHide(list.shown);
  const canAdd = !!saved.data && !locked;
  const runnable = entry.enabled && entry.path !== null;

  const keep = (id: string) => setKept((current) => new Set(current).add(id));
  const setHidden = (id: string, hidden: boolean) => {
    setHeld((current) => (current.has(id) ? current : new Map(current).set(id, !hidden)));
    save.mutate({ hidden: hidden ? [...pref.hidden, id] : pref.hidden.filter((other) => other !== id) });
  };
  const hideAll = () => {
    const { hidden, ids } = bulk;
    const before = pref.hidden;
    setHeld(new Map());
    save.mutate({ hidden: hidden ? [...before, ...ids] : before.filter((id) => !ids.includes(id)) });
    let title = hidden
      ? t("{count} models hidden from the model picker", { count: ids.length })
      : t("{count} models shown in the model picker", { count: ids.length });
    if (ids.length === 1)
      title = hidden ? t("1 model hidden from the model picker") : t("1 model shown in the model picker");
    notify({
      type: "success",
      title,
      duration: UNDO_TOAST_MS,
      action: { label: t("Undo"), onClick: () => save.mutate({ hidden: before }) },
    });
  };
  const move = (id: string, step: -1 | 1) => {
    const order = moveModel(list.rows, id, step);
    if (!order) return;
    keep(id);
    save.mutate({ order: [...order, ...pref.order.filter((other) => !order.includes(other))] });
  };
  const saveCustom = async (next: string[]) => {
    client.setQueryData(
      providerModelsKey(entry.id),
      await saveProviderModels(entry.id, { ...saved.data!, customModels: next }),
    );
  };
  const removeCustom = async (id: string) => {
    try {
      await saveCustom(customModels.filter((other) => other !== id));
    } catch (error) {
      notify({ type: "error", title: t("Could not save the models"), description: String(error) });
      return true;
    }
    if (pref.order.includes(id)) save.mutate({ order: pref.order.filter((other) => other !== id) });
    if (starred.has(id)) save.mutate({ star: id });
    return true;
  };

  let description = t("Turn a model off to hide it from the model picker.");
  if (list.rows.length === 0) {
    description = entry.models === "none" || runnable ? t(MODEL_SOURCE[entry.models]) : "";
    if (!description) description = t("No models yet. They appear here once this provider is set up.");
  }
  let empty = "";
  if (status && reported.length === 0 && ["codex", "fx", "kiro"].includes(entry.models))
    empty = status.auth.state === "signed_out" ? t("Sign in to list the models.") : t("The agent listed no models.");
  const groupLabel = ({ group }: ListedModel) => {
    if (group === "hidden") return t("Hidden from picker");
    if (list.favorites === 0) return "";
    return group === "favorite" ? t("Favorites") : t("All");
  };
  const bulkButton = list.rows.length > 1 && bulk.ids.length > 0 && (
    <Button size="sm" variant="ghost" onClick={hideAll}>
      {bulkLabel(bulk, list.filtering, t)}
    </Button>
  );

  return (
    <Section
      title={t("Models")}
      description={description}
      action={
        <div className="flex flex-wrap items-center justify-end gap-1">
          {entry.models === "session" && (
            <Button size="sm" variant="ghost" loading={checking} disabled={!runnable} onClick={onLoadModels}>
              {t("Load models")}
            </Button>
          )}
          {!list.filterable && bulkButton}
          {canAdd && !adding && (
            <Button size="sm" variant="ghost" onClick={() => setAdding(true)}>
              <span className="flex items-center gap-1.5">
                <Icon name="plus" />
                {t("Add custom model")}
              </span>
            </Button>
          )}
        </div>
      }
    >
      {entry.id === "fx" &&
        status?.steps
          .filter((step) => step.detail.startsWith("fx login") || step.detail.endsWith("configuration in fx."))
          .map((step) => (
            <p key={step.name} className="text-xs text-secondary">
              {step.name} · <code>{step.detail}</code>
            </p>
          ))}
      {canAdd && adding && (
        <AddModel
          problem={(id) => customModelProblem(id, reported, customModels, t)}
          add={async (id) => {
            await saveCustom([...customModels, id]);
            setFilter("");
          }}
          close={() => setAdding(false)}
        />
      )}
      {list.filterable && (
        <div className="flex flex-wrap items-center gap-2">
          <div className="w-56 min-w-0">
            <Input
              label=""
              aria-label={t("Filter models")}
              placeholder={t("Filter models")}
              value={filter}
              spellCheck={false}
              onChange={(event) => setFilter(event.target.value)}
              onKeyDown={(event) => {
                if (event.key !== "Escape" || event.nativeEvent.isComposing || !filter) return;
                event.stopPropagation();
                setFilter("");
              }}
            />
          </div>
          <span className="text-xs text-secondary">{modelCounts(list, t)}</span>
          <div className="ml-auto">{bulkButton}</div>
        </div>
      )}
      {list.filtering && list.shown.length === 0 && (
        <div className="flex items-center gap-3">
          <p className="text-sm text-secondary">{t("No models match.")}</p>
          <Button size="sm" variant="ghost" onClick={() => setFilter("")}>
            {t("Clear filter")}
          </Button>
        </div>
      )}
      {visible.length > 0 && (
        <div role="list" aria-label={t("Models")} className="rounded-panel border border-border/60 bg-surface p-1">
          {visible.map((row, index) => {
            const place = list.rows.indexOf(row);
            const label = visible[index - 1]?.group === row.group ? "" : groupLabel(row);
            return (
              <div key={row.model.id} role="listitem">
                {label && <p className="px-2 pt-2 pb-1 text-xs text-secondary">{label}</p>}
                <ModelRow
                  row={row}
                  up={list.rows[place - 1]?.group === row.group}
                  down={list.rows[place + 1]?.group === row.group}
                  reorders={!list.filtering}
                  onMove={(step) => move(row.model.id, step)}
                  onStar={() => {
                    keep(row.model.id);
                    save.mutate({ star: row.model.id });
                  }}
                  onHide={(hidden) => setHidden(row.model.id, hidden)}
                  onRemove={canAdd ? () => setRemoving(row.model) : undefined}
                />
              </div>
            );
          })}
        </div>
      )}
      {folded.length < list.shown.length && (
        <Button size="sm" variant="secondary" aria-expanded={showAll} onClick={() => setShowAll(!showAll)}>
          {foldLabel(showAll, list.filtering, list.shown.length, t)}
        </Button>
      )}
      {empty && <p className="text-xs text-secondary">{empty}</p>}
      {(save.error || saved.error) && (
        <p role="alert" className="text-xs text-danger">
          {String(save.error ?? saved.error)}
        </p>
      )}
      {removing && (
        <ConfirmDialog
          title={t("Remove {name}?", { name: removing.name })}
          description={t("This also removes its name, favorite and place in the list.")}
          confirmLabel={t("Remove")}
          danger
          onConfirm={() => removeCustom(removing.id)}
          onClose={() => setRemoving(null)}
        />
      )}
    </Section>
  );
}

function bulkLabel(
  { hidden, ids }: ReturnType<typeof bulkHide>,
  filtering: boolean,
  t: ReturnType<typeof useTranslation>,
) {
  if (!filtering) return hidden ? t("Hide all") : t("Show all");
  if (ids.length === 1) return hidden ? t("Hide 1 match") : t("Show 1 match");
  return hidden ? t("Hide {count} matches", { count: ids.length }) : t("Show {count} matches", { count: ids.length });
}

function foldLabel(open: boolean, filtering: boolean, count: number, t: ReturnType<typeof useTranslation>) {
  if (open) return t("Show less");
  return filtering ? t("Show all {count} matches", { count }) : t("Show all {count} models", { count });
}

function AddModel({
  problem,
  add,
  close,
}: {
  problem: (id: string) => string;
  add: (id: string) => Promise<void>;
  close: () => void;
}) {
  const t = useTranslation();
  const [id, setId] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const submit = async () => {
    const found = problem(id.trim());
    setError(found);
    if (found) return;
    setSaving(true);
    try {
      await add(id.trim());
      close();
    } catch (failure) {
      setError(String(failure));
      setSaving(false);
    }
  };
  return (
    <form
      className="flex flex-col gap-3 rounded-panel border border-border/60 bg-surface p-3"
      onSubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || event.nativeEvent.isComposing) return;
        event.stopPropagation();
        close();
      }}
    >
      <Input
        label={t("Model ID")}
        placeholder="model-slug"
        value={id}
        error={error || undefined}
        autoFocus
        autoComplete="off"
        spellCheck={false}
        readOnly={saving}
        onChange={(event) => {
          setId(event.target.value);
          setError("");
        }}
      />
      <div className="flex gap-2">
        <Button type="submit" size="sm" loading={saving}>
          {t("Add")}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={close}>
          {t("Cancel")}
        </Button>
      </div>
    </form>
  );
}

function ModelRow({
  row: { model, custom, hidden, group },
  up,
  down,
  reorders,
  onMove,
  onStar,
  onHide,
  onRemove,
}: {
  row: ListedModel;
  up: boolean;
  down: boolean;
  reorders: boolean;
  onMove: (step: -1 | 1) => void;
  onStar: () => void;
  onHide: (hidden: boolean) => void;
  onRemove: (() => void) | undefined;
}) {
  const t = useTranslation();
  const { id, name } = model;
  const favorite = group === "favorite";
  const line = [model.description, effortsText(model)].filter(Boolean).join(" · ");
  let picker = hidden ? t("Hidden from picker") : t("Shown in picker");
  if (custom) picker = t("Custom models are always shown in the picker");
  return (
    <div className="group/model flex min-h-9 items-center gap-1 rounded-md px-2 py-1 hover:bg-foreground/[0.04] pointer-coarse:min-h-11">
      <div className="min-w-0 flex-1" title={id}>
        <div className="flex min-w-0 items-baseline gap-2">
          <span className={cn("truncate text-sm", hidden && "text-secondary")}>{name}</span>
          {model.default && (
            <Badge size="sm" tone="info">
              {t("Default")}
            </Badge>
          )}
          {custom && <span className="flex-none text-xs text-secondary">{t("custom")}</span>}
          {id !== name && <code className="min-w-0 truncate font-mono text-xs text-secondary">{id}</code>}
        </div>
        {line && <p className="truncate text-xs text-secondary">{line}</p>}
      </div>
      {reorders && (
        <span className={cn("flex flex-none", hidden ? "invisible" : ON_ROW)}>
          <Button
            size="sm"
            variant="ghost"
            aria-label={t("Move {name} up", { name })}
            title={t("Move up")}
            disabled={!up}
            onClick={() => onMove(-1)}
          >
            <Icon name="arrow-up" />
          </Button>
          <Button
            size="sm"
            variant="ghost"
            aria-label={t("Move {name} down", { name })}
            title={t("Move down")}
            disabled={!down}
            onClick={() => onMove(1)}
          >
            <Icon name="arrow-down" />
          </Button>
        </span>
      )}
      {custom && onRemove && (
        <Button
          size="sm"
          variant="ghost"
          aria-label={t("Remove {name}", { name })}
          title={t("Remove")}
          onClick={onRemove}
        >
          <Icon name="close" />
        </Button>
      )}
      <span className={cn("flex flex-none", !favorite && ON_ROW)}>
        <Button
          size="sm"
          variant="ghost"
          aria-label={favorite ? t("Remove {name} from favorites", { name }) : t("Add {name} to favorites", { name })}
          title={favorite ? t("Remove from favorites") : t("Add to favorites")}
          onClick={onStar}
        >
          <Icon name={favorite ? "star-fill" : "star"} className={favorite ? "text-warning" : undefined} />
        </Button>
      </span>
      <span title={picker} className="flex flex-none items-center">
        <Switch
          aria-label={t("Show {name} in the model picker", { name })}
          checked={!hidden}
          disabled={custom}
          onCheckedChange={(shown) => onHide(!shown)}
        />
      </span>
    </div>
  );
}
