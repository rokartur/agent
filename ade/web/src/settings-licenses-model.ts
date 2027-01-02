/** The notices that have every word of `query` in their name, version or license. */
export function searchNotices<T extends { name: string; version?: string; license: string }>(
  notices: readonly T[],
  query: string,
): readonly T[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return notices.filter(({ name, version, license }) => {
    const text = `${name} ${version ?? ""} ${license}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });
}
