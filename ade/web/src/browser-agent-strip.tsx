// Under the address bar of a tab an agent opened: who has the tab, and the dialog its page waits on. The words and who
// may answer are T3 Code's, apps/web/src/browser/ServerBrowserSurface.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useState } from "react";
import type { AgentBrowser, AgentBrowserAction, AgentDialog } from "./agent-browsers";
import { useTranslation } from "./internationalization";

type Act = (action: AgentBrowserAction) => void;

export function AgentStrip({ agent, act }: { agent: AgentBrowser; act: Act }) {
  const t = useTranslation();
  return (
    <>
      <div
        role="group"
        aria-label={t("Agent browser")}
        data-agent-control={agent.human ? "human" : "agent"}
        className="flex flex-none items-center gap-2 border-b border-border-subtle px-3 py-1 text-xs transition-opacity duration-(--duration-standard) starting:opacity-0"
      >
        <span role="status" className="min-w-0 flex-1 truncate text-secondary">
          {agent.human ? t("You have control") : t("Agent has control")}
        </span>
        <Button size="xs" variant="secondary" onClick={() => act({ kind: "control", human: !agent.human })}>
          {agent.human ? t("Release control") : t("Take control")}
        </Button>
      </div>
      {agent.dialog && (
        <PageDialog
          // Each dialog starts with its own answer.
          key={`${agent.dialog.type}:${agent.dialog.message}:${agent.dialog.defaultValue}`}
          dialog={agent.dialog}
          human={agent.human}
          act={act}
        />
      )}
    </>
  );
}

function PageDialog({ dialog, human, act }: { dialog: AgentDialog; human: boolean; act: Act }) {
  const t = useTranslation();
  const [answer, setAnswer] = useState(dialog.defaultValue);
  const prompt = dialog.type === "prompt";
  const reply = (accept: boolean) => act({ kind: "dialog", accept, promptText: accept && prompt ? answer : null });
  return (
    // No dialog role: the page below keeps its place, and the tab hides a native view under a dialog.
    <form
      role="group"
      aria-label={t("Browser dialog")}
      className="flex flex-none flex-col gap-2 border-b border-border-subtle px-3 py-2 text-xs transition-opacity duration-(--duration-standard) starting:opacity-0"
      onSubmit={(event) => {
        event.preventDefault();
        if (human) reply(true);
      }}
    >
      <p role="alert" className="max-h-24 overflow-y-auto text-sm break-words whitespace-pre-wrap">
        {dialog.message || (dialog.type === "beforeunload" && t("Changes on this page may not be saved."))}
      </p>
      {human ? (
        <>
          {prompt && (
            <Input
              label={t("Dialog response")}
              hideLabel
              value={answer}
              onChange={(event) => setAnswer(event.target.value)}
            />
          )}
          <div className="flex justify-end gap-2">
            {dialog.type !== "alert" && (
              <Button type="button" size="sm" variant="secondary" onClick={() => reply(false)}>
                {t("Dismiss")}
              </Button>
            )}
            <Button type="submit" size="sm" variant="primary">
              {t("Accept")}
            </Button>
          </div>
        </>
      ) : (
        <p className="text-secondary">{t("Take control to respond.")}</p>
      )}
    </form>
  );
}
