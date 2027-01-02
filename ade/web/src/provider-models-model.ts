// The list of models on a provider's page. Adapted from T3 Code, packages/client-runtime/src/providerModels.ts and
// customModelEditor.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import type { Translate } from "./internationalization";
import type { Model } from "./providers";

const FILTER_THRESHOLD = 8;
const FOLD_ROWS = 20;
// Folding away only a few rows costs a click and saves no space.
const FOLD_THRESHOLD = 25;

export type ModelGroup = "favorite" | "visible" | "hidden";

export interface ListedModel {
  model: Model;
  custom: boolean;
  group: ModelGroup;
  /** Left out of the model picker. A custom model always shows there. */
  hidden: boolean;
}

export interface ModelLists {
  models: readonly Model[];
  customModels: readonly string[];
  names: Readonly<Record<string, string>>;
  hidden: readonly string[];
  favorites: ReadonlySet<string>;
  order: readonly string[];
}

const unreported = (id: string): Model => ({
  id,
  name: id,
  description: "",
  default: false,
  efforts: [],
  default_effort: "",
});

/** Favorites, then the shown models, then the hidden ones, each in the saved order. `held` keeps a model that was
 * just turned on or off in its group: true for hidden. */
export function listModels(lists: ModelLists, held: ReadonlyMap<string, boolean>, filter: string) {
  const reported = new Set(lists.models.map(({ id }) => id));
  const added = lists.customModels.filter((id) => !reported.has(id));
  const custom = new Set(added);
  // A favorite the provider no longer reports still needs a row, or its star could never be cleared.
  const lost = [...lists.favorites].filter((id) => !reported.has(id) && !custom.has(id));
  const hiddenIds = new Set(lists.hidden);
  const places = new Map(lists.order.map((id, index) => [id, index]));
  const place = ({ id }: Model) => places.get(id) ?? Infinity;
  const placed = [...lists.models, ...added.map(unreported), ...lost.map(unreported)]
    .toSorted((a, b) => (place(a) === place(b) ? 0 : place(a) - place(b)))
    .map((reportedModel): ListedModel => {
      const model = { ...reportedModel, name: lists.names[reportedModel.id] || reportedModel.name || reportedModel.id };
      const hidden = !custom.has(model.id) && hiddenIds.has(model.id);
      let group: ModelGroup = "visible";
      if (lists.favorites.has(model.id)) group = "favorite";
      else if (!custom.has(model.id) && (held.get(model.id) ?? hidden)) group = "hidden";
      return { model, custom: custom.has(model.id), hidden, group };
    });
  const rows = (["favorite", "visible", "hidden"] as const).flatMap((group) =>
    placed.filter((row) => row.group === group),
  );
  const filterable = rows.length > FILTER_THRESHOLD;
  const needle = filter.trim().toLowerCase();
  const filtering = filterable && needle !== "";
  const matches = ({ model }: ListedModel) =>
    model.name.toLowerCase().includes(needle) || model.id.toLowerCase().includes(needle);
  return {
    rows,
    shown: filtering ? rows.filter(matches) : rows,
    filterable,
    filtering,
    favorites: rows.filter(({ group }) => group === "favorite").length,
    hidden: rows.filter((row) => row.hidden).length,
  };
}

/** The first rows of a long list, plus every favorite, custom model and `kept` one further down. */
export function foldModels(rows: readonly ListedModel[], kept: ReadonlySet<string>): readonly ListedModel[] {
  if (rows.length <= FOLD_THRESHOLD) return rows;
  return rows.filter(
    ({ model, group, custom }, index) => index < FOLD_ROWS || group === "favorite" || custom || kept.has(model.id),
  );
}

/** What one press hides or shows: only the models the filter leaves, and only those it changes. */
export function bulkHide(shown: readonly ListedModel[]) {
  const targets = shown.filter(({ custom }) => !custom);
  const visible = targets.filter((row) => !row.hidden);
  const hidden = visible.length > 0;
  return { hidden, ids: (hidden ? visible : targets).map(({ model }) => model.id) };
}

/** The order to save with a model one place up or down in its group, or null when it cannot move. */
export function moveModel(rows: readonly ListedModel[], id: string, step: -1 | 1): string[] | null {
  const from = rows.findIndex(({ model }) => model.id === id);
  if (from < 0 || rows[from + step]?.group !== rows[from]!.group) return null;
  const order = rows.map(({ model }) => model.id);
  order.splice(from + step, 0, ...order.splice(from, 1));
  return order;
}

/** "40 models · 3 favorites · 28 hidden" */
export function modelCounts(list: ReturnType<typeof listModels>, t: Translate): string {
  const counts = [list.rows.length === 1 ? t("1 model") : t("{count} models", { count: list.rows.length })];
  if (list.favorites === 1) counts.push(t("1 favorite"));
  if (list.favorites > 1) counts.push(t("{count} favorites", { count: list.favorites }));
  if (list.hidden > 0) counts.push(t("{count} hidden", { count: list.hidden }));
  return counts.join(" · ");
}

/** Why `id` cannot be added as a custom model; empty when it can. */
export function customModelProblem(
  id: string,
  models: readonly Model[],
  customModels: readonly string[],
  t: Translate,
): string {
  if (!id) return t("Enter a model ID.");
  if (models.some((model) => model.id === id)) return t("That model is already built in.");
  return customModels.includes(id) ? t("That custom model is already saved.") : "";
}
