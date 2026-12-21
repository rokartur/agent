import type { HistoryEntry, PromptHistory } from "./composer-history";
import type { Row } from "./thread";

/** The transcript already carries the sent prompts, including verified rows above /clear.
 * Read them in pages on ArrowUp. No extra CLI request, draft text or attachment data is needed. */
export class SessionPrompts {
  private owner = "";
  private count = 0;
  private revision = 0;
  constructor(private readonly pageSize = 50) {}

  read(owner: string, rows: readonly Row[]): PromptHistory {
    if (owner !== this.owner) {
      this.owner = owner;
      this.count = this.pageSize;
    }
    const revision = ++this.revision;
    const entries: HistoryEntry[] = [];
    for (let i = rows.length - 1; i >= 0; i--) {
      const row = rows[i];
      if (row.kind !== "user") continue;
      const text = row.text.trim();
      if (!text || entries.at(-1)?.text === text) continue;
      if (entries.length === this.count) {
        return {
          entries: entries.reverse(),
          earlier: async () => {
            if (revision === this.revision) this.count += this.pageSize;
          },
        };
      }
      entries.push({ id: String(row.id), text });
    }
    return { entries: entries.reverse(), earlier: null };
  }
}
