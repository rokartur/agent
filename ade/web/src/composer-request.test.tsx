// The whole composer rendered to a string: what it shows depends on whether the agent waits for an answer, and the
// window says "no request" with `undefined` (`openRequest` of `thread.ts`), not with null.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ComponentProps } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";
import { Composer } from "./composer.tsx";

// The inbox of prompts linked from outside reads a store that has no snapshot for a render to a string.
vi.mock("./desktop-linked-prompt", () => ({ LinkedPromptInbox: () => null }));

type Props = ComponentProps<typeof Composer>;

function draw(over: Partial<Props>) {
  const props: Props = {
    id: "session",
    draft: "",
    draftAttachments: [],
    served: true,
    cloneReason: null,
    missingAgent: false,
    retry: () => {},
    working: false,
    enterSends: true,
    config: [],
    commands: [],
    agent: [],
    onAgentSwitched: async () => {},
    usage: null,
    cost: null,
    request: undefined,
    ...over,
  };
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <Composer {...props} />
    </QueryClientProvider>,
  );
}

describe("a composer the agent asks nothing of (CHAT-08, SES-01)", () => {
  test("no request, said with undefined, leaves the predicted prompt in the empty field", () => {
    const markup = draw({ suggestion: "Now list the varieties." });
    expect(markup).toContain('aria-label="Use suggested prompt"');
    expect(markup).toContain("Now list the varieties.");
  });

  test("an open request takes the predicted prompt away and shows what is asked", () => {
    const markup = draw({
      suggestion: "Now list the varieties.",
      working: true,
      request: {
        id: 7,
        kind: "permission",
        request: 1,
        title: "Run the tests?",
        options: [],
        tool: null,
        answer: null,
      },
    });
    expect(markup).toContain("Run the tests?");
    expect(markup).not.toContain('aria-label="Use suggested prompt"');
  });

  test("the row under the composer shows for a new thread only (CHAT-07)", () => {
    const controls = <button type="button">Choose workspace</button>;
    expect(draw({ workspaceControls: controls, pristine: true })).toContain("Choose workspace");
    expect(draw({ workspaceControls: controls })).not.toContain("Choose workspace");
    expect(draw({ workspaceControls: controls, persistContextRow: true })).toContain("Choose workspace");
    expect(draw({ pristine: true })).not.toContain("composer-meta");
  });
});
