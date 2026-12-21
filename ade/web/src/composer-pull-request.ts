// A pull request picked from the `#` menu goes to the agent as a text attachment: its title, description and diff.
// The agent then reads it as it reads any attached file, whatever adapter runs it.

/** A diff longer than this is cut, and the file says so. */
export const PULL_REQUEST_DIFF_LIMIT = 256 * 1024;

export const pullRequestFileName = (number: number) => `pull-request-${number}.md`;

type PullRequest = {
  number: number;
  title?: string;
  body?: string;
  url?: string;
  author?: string;
  base?: string;
  head?: string;
  state?: string;
  /** The unified diff. */
  patch?: string;
};

/** The fence that can hold `text`: one backtick longer than the longest run in it. */
function fenceFor(text: string) {
  let longest = 2;
  for (const run of text.match(/`+/gu) ?? []) longest = Math.max(longest, run.length);
  return "`".repeat(longest + 1);
}

/** The Markdown of the attachment. Parts the host did not give are left out, not written as empty headings. */
export function pullRequestDocument(pull: PullRequest) {
  const lines = [`# Pull request #${pull.number}${pull.title ? `: ${pull.title}` : ""}`, ""];
  const facts = [
    pull.url && `URL: ${pull.url}`,
    pull.author && `Author: ${pull.author}`,
    pull.state && `State: ${pull.state}`,
    pull.head && pull.base && `Branch: ${pull.head} into ${pull.base}`,
  ].filter((fact): fact is string => Boolean(fact));
  if (facts.length) lines.push(...facts, "");
  const body = pull.body?.trim();
  if (body) lines.push("## Description", "", body, "");
  const patch = pull.patch?.trimEnd();
  if (patch) {
    const cut = patch.length > PULL_REQUEST_DIFF_LIMIT;
    const shown = cut ? patch.slice(0, PULL_REQUEST_DIFF_LIMIT) : patch;
    const fence = fenceFor(shown);
    lines.push("## Diff", "", `${fence}diff`, shown, fence, "");
    if (cut)
      lines.push(
        `The diff is cut after ${PULL_REQUEST_DIFF_LIMIT.toLocaleString("en-US")} of ${patch.length.toLocaleString("en-US")} characters.`,
        "",
      );
  }
  return lines.join("\n");
}

const text = (value: unknown) => (typeof value === "string" ? value : undefined);

/** The fields of the attachment from what the host returned for the pull request, which is JSON of the host's shape. */
export function pullRequestOf(number: number, item: unknown, patch: string, state?: string): PullRequest {
  const fields = typeof item === "object" && item !== null ? (item as Record<string, unknown>) : {};
  const author = fields.author;
  return {
    number,
    title: text(fields.title),
    body: text(fields.body),
    url: text(fields.url),
    author:
      typeof author === "object" && author !== null ? text((author as Record<string, unknown>).login) : text(author),
    base: text(fields.baseRefName),
    head: text(fields.headRefName),
    state,
    patch,
  };
}
