// What a tool call does, shown the same in the transcript and beside the answers of its approval.
import { pushHooks } from "./push-hooks";
import { PushHooks } from "./push-hooks-view";
import type { RecordedDiff as Diff } from "./diff-request";
import { DiffPreview } from "./recorded-diff";
import { ShellCommandBlock } from "./shell-command-block";
import "./work-row.css";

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
      {typeof command === "string" && <ShellCommandBlock command={command} />}
      {(content ?? []).filter(isDiff).map((diff, ix) => (
        <DiffPreview key={ix} diff={diff} />
      ))}
    </>
  );
}

export function Code({ children }: { children: string }) {
  return (
    <pre className="work-code max-h-80 overflow-auto wrap-anywhere whitespace-pre-wrap text-muted select-text">
      {children}
    </pre>
  );
}

/** The arguments of a call, one on each line. */
export function Arguments({ input }: { input: object }) {
  return (
    <div className="work-code max-h-80 overflow-auto wrap-anywhere whitespace-pre-wrap text-foreground/85 select-text">
      {Object.entries(input).map(([name, value]) => (
        <p key={name}>
          <span className="text-muted">{name} </span>
          {typeof value === "string" ? value : JSON.stringify(value)}
        </p>
      ))}
    </div>
  );
}
