// What a tool call does, shown the same in the transcript and beside the answers of its approval.
import type { IconName } from "../icons";
import { pushHooks } from "./push-hooks";
import { PushHooks } from "./push-hooks-view";
import type { RecordedDiff as Diff } from "./diff-request";
import { DiffPreview } from "./recorded-diff";

export function kindIcon(kind: string): IconName {
  const icons: { [kind: string]: IconName } = {
    read: "file-text",
    edit: "replace",
    delete: "delete",
    move: "arrow-right",
    search: "search",
    execute: "square-terminal",
    fetch: "globe",
    think: "bot",
  };
  return icons[kind] ?? "settings-2";
}

export function isDiff(item: unknown): item is Diff {
  return (item as { type?: string }).type === "diff";
}

/** What a permission request is about: the command it runs or the diffs it makes. */
export function ToolPreview({ tool }: { tool: unknown }) {
  const { content, rawInput } = (tool ?? {}) as { content?: unknown[]; rawInput?: { command?: unknown } };
  const command = rawInput?.command;
  const hooks = pushHooks(tool);
  return (
    <>
      {hooks && <PushHooks hooks={hooks} />}
      {typeof command === "string" && <Code>{`$ ${command}`}</Code>}
      {(content ?? []).filter(isDiff).map((diff, ix) => (
        <DiffPreview key={ix} diff={diff} />
      ))}
    </>
  );
}

export function Code({ children }: { children: string }) {
  return (
    <pre className="overflow-x-auto rounded-md bg-surface-muted p-2 font-mono text-xs whitespace-pre-wrap">
      {children}
    </pre>
  );
}
