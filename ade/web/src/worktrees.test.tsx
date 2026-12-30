// The presentational parts of worktrees.tsx rendered to a string: what the user reads and which buttons exist.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { ScriptApprovalBody } from "./worktrees.tsx";

const noop = () => {};
const html = (node: Parameters<typeof renderToStaticMarkup>[0]) => renderToStaticMarkup(node);

describe("the script approval", () => {
  const script = {
    script: "rm -rf build && bun install",
    file: "agent.json",
    hash: "0123456789abcdef0123",
    approved: false,
  };

  test("writes out a character that would hide or reorder what runs", () => {
    const hiding = { ...script, script: "echo ok\r\nprintf '\u001b[1m' \u202e\u2028\u200d\tdone" };
    const out = html(<ScriptApprovalBody script={hiding} onApprove={noop} onSkip={noop} onCancel={noop} />);
    expect(out).toContain("echo ok\\u{000d}\nprintf &#x27;\\u{001b}[1m&#x27; \\u{202e}\\u{2028}\\u{200d}\tdone");
  });
});
