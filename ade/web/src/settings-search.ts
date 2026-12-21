// The search over the settings: which rows a query finds and in what order.
// Adapted from T3 Code, apps/web/src/components/settings/settingsSearch.ts and packages/shared/src/searchRanking.ts at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.

/** One row the search can land on. */
export interface SettingsSearchItem {
  /** The row's element id, unless `targetId` names another element to reveal. */
  readonly id: string;
  /** The English title; shown in the active language. */
  readonly title: string;
  /** The id of the section the row is on. */
  readonly section: string;
  readonly targetId?: string;
  /** Words that find the row though its title does not carry them. */
  readonly searchTerms?: readonly string[];
  /** Sorts after every other result, whatever its rank. */
  readonly secondary?: boolean;
}

export interface SettingsSearchContext {
  /** A section's English name by its id. */
  readonly label: (section: string) => string;
  /** A message in the active language. */
  readonly translate: (source: string) => string;
}

const NON_ASCII = /[\u0080-\uffff]/;

/** Accents dropped, lower case, spaces collapsed: for matching names as typed. */
export function normalizeSearchText(value: string): string {
  // ASCII is unchanged by NFKD, mark removal, and the final-sigma fold.
  if (!NON_ASCII.test(value)) return value.toLowerCase().replace(/\s+/g, " ").trim();
  return (
    value
      .normalize("NFKD")
      // Fold accents, presentation selectors and optional Arabic marks, not vowel signs that distinguish words.
      .replace(/(?=\p{M})[\p{Diacritic}\p{Variation_Selector}\p{scx=Arabic}]/gu, "")
      .toLowerCase()
      .replace(/ς/g, "σ")
      .replace(/\s+/g, " ")
      .trim()
  );
}

function titleMatchRank(title: string, query: string, queryTokens: readonly string[]): number {
  if (title === query) return 5;
  if (title.startsWith(query)) return 4;
  if (title.includes(query)) return 3;
  return queryTokens.every((token) => title.includes(token)) ? 2 : 0;
}

/**
 * The rows `query` finds. Every word of the query must appear in the row's title, its section's name or its search
 * terms, in English or in the active language; a match in the title ranks first.
 */
export function searchSettings(
  query: string,
  items: readonly SettingsSearchItem[],
  { label, translate }: SettingsSearchContext,
): readonly SettingsSearchItem[] {
  const normalizedQuery = normalizeSearchText(query);
  if (normalizedQuery.length === 0) return [];
  const queryTokens = normalizedQuery.split(" ");

  return items
    .flatMap((item, index) => {
      const title = normalizeSearchText(item.title);
      // The title as displayed, so search also works in the active language.
      const displayedTitle = normalizeSearchText(translate(item.title));
      const section = label(item.section);
      const fields = [
        title,
        normalizeSearchText(section),
        displayedTitle,
        normalizeSearchText(translate(section)),
        ...(item.searchTerms ?? []).map((term) => normalizeSearchText(term)),
        ...(item.searchTerms ?? []).map((term) => normalizeSearchText(translate(term))),
      ];
      if (!queryTokens.every((token) => fields.some((field) => field.includes(token)))) return [];

      const rank = Math.max(
        titleMatchRank(title, normalizedQuery, queryTokens),
        titleMatchRank(displayedTitle, normalizedQuery, queryTokens),
        fields.some((field) => field.includes(normalizedQuery)) ? 1 : 0,
      );
      return [{ item, index, rank }];
    })
    .toSorted(
      (left, right) =>
        Number(left.item.secondary ?? false) - Number(right.item.secondary ?? false) ||
        right.rank - left.rank ||
        left.index - right.index,
    )
    .map(({ item }) => item);
}
