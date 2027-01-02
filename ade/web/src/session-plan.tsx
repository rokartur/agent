import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "./internationalization";
import { sessionAction, type SessionReply } from "./ipc";
import { composing } from "./keys";

const actions = ["/plan implement", "/plan export", "/plan continue"];
export function planReady(command: string, reply: SessionReply) {
  return (
    !reply.panel &&
    command.trim() === "/plan" &&
    actions.every((action) => reply.choices.some((item) => item.command === action))
  );
}
type Choices = SessionReply["choices"];
export function SessionPlan({
  session,
  reply,
  run,
  pending,
  error,
  close,
}: {
  session: string;
  reply: SessionReply;
  run: (command: string) => void;
  pending: boolean;
  error: string;
  close: () => void;
}) {
  const t = useTranslation();
  const [step, show] = useState<"plan" | "fresh" | "model">("plan");
  const [models, setModels] = useState<Choices>([]);
  const [levels, setLevels] = useState<Choices>([]);
  const [failure, setFailure] = useState("");
  const [loading, setLoading] = useState(false);
  const active = useRef(false);
  const body = useRef<HTMLDivElement>(null);
  const buttons = () => Array.from(body.current?.querySelectorAll<HTMLButtonElement>("[data-plan-row]") ?? []);
  const current = (choices: Choices) =>
    Math.max(
      0,
      choices.findIndex((choice) => choice.label.startsWith("✓ ")),
    );
  const busy = loading || pending;
  const ready = step === "plan";
  const row = useRef(0);
  useLayoutEffect(() => {
    if (!busy) buttons()[row.current]?.focus();
  }, [step, busy]);
  const move = (next: typeof step, index: number) => {
    row.current = index;
    show(next);
  };
  const back = () => {
    if (busy) return;
    setFailure("");
    if (step === "model") move("fresh", 0);
    else if (step === "fresh") move("plan", 0);
    else run("/plan continue");
  };
  const refresh = async (index: number, command?: string) => {
    if (active.current) return;
    active.current = true;
    setLoading(true);
    setFailure("");
    try {
      if (command) await sessionAction(session, "command", command);
      const model = await sessionAction(session, "command", "/model");
      const effort = await sessionAction(session, "command", "/effort");
      const choices = model.choices.filter((item) => item.command.startsWith("/model set "));
      const options = effort.choices.filter((item) => /^\/effort [a-z]+$/.test(item.command));
      if (!choices.length || !options.length) {
        throw new Error(t("The agent did not offer any models or effort levels."));
      }
      setModels(choices);
      setLevels(options);
      move("fresh", index);
    } catch (e) {
      setFailure(String(e));
    } finally {
      active.current = false;
      setLoading(false);
    }
  };
  const cycle = (by: number) => void refresh(1, levels[(current(levels) + by + levels.length) % levels.length].command);
  const choose = (action: string) => (action === actions[0] ? void refresh(2) : run(action));
  const rows = actions.map((action) => reply.choices.find((item) => item.command === action)!);
  const label = (choices: Choices) => choices[current(choices)]?.label.replace(/^✓ /, "");
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) back();
      }}
    >
      <DialogPopup
        size="xl"
        data-no-default={step === "fresh" || undefined}
        initialFocus={() => buttons()[row.current] ?? body.current}
        onKeyDownCapture={(event) => {
          if (busy || composing(event.nativeEvent) || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey)
            return;
          const key = event.key;
          const items = buttons();
          const at = items.indexOf(event.target as HTMLButtonElement);
          if (ready && /^[123]$/.test(key)) {
            event.preventDefault();
            if (!event.repeat) choose(actions[Number(key) - 1]);
          } else if (key === "ArrowDown" || key === "ArrowUp") {
            event.preventDefault();
            items[Math.min(items.length - 1, Math.max(0, at + (key === "ArrowDown" ? 1 : -1)))]?.focus();
          } else if (step === "fresh" && at === 1 && (key === "ArrowLeft" || key === "ArrowRight")) {
            event.preventDefault();
            if (!event.repeat) cycle(key === "ArrowLeft" ? -1 : 1);
          } else if (key === "Enter" && event.repeat) event.preventDefault();
        }}
      >
        <DialogHeader
          title="/plan"
          description={ready ? t("Plan ready") : step === "model" ? t("Choose model") : t("Start fresh and implement")}
        />
        <DialogBody>
          <div ref={body} tabIndex={-1} className="flex max-h-[72vh] flex-col gap-2 text-sm">
            {ready && (
              <pre
                tabIndex={0}
                className="min-h-8 shrink overflow-auto font-mono text-xs whitespace-pre-wrap select-text"
              >
                {reply.text}
              </pre>
            )}
            <div className="flex shrink-0 max-h-[42vh] flex-col gap-1 overflow-y-auto">
              {ready ? (
                rows.map((choice) => (
                  <Button
                    data-plan-row=""
                    key={choice.command}
                    variant="secondary"
                    disabled={busy}
                    onClick={() => choose(choice.command)}
                  >
                    {choice.label}
                  </Button>
                ))
              ) : step === "model" ? (
                models.map((choice) => (
                  <Button
                    key={choice.command}
                    data-plan-row=""
                    variant="secondary"
                    disabled={busy}
                    onClick={() => void refresh(0, choice.command)}
                  >
                    {choice.label}
                  </Button>
                ))
              ) : (
                <>
                  <Button
                    data-plan-row=""
                    variant="secondary"
                    disabled={busy}
                    onClick={() => move("model", current(models))}
                  >
                    {t("Model")}: {label(models)}
                  </Button>
                  <Button data-plan-row="" variant="secondary" disabled={busy} onClick={() => cycle(1)}>
                    {t("Effort")}: {label(levels)}
                  </Button>
                  <Button data-plan-row="" disabled={busy} onClick={() => run(actions[0])}>
                    {t("Start")}
                  </Button>
                </>
              )}
            </div>
            {busy && <p role="status">{t("Waiting for Agent…")}</p>}
            {(error || failure) && (
              <p role="alert" className="text-danger">
                {error || failure}
              </p>
            )}
            <div className="flex flex-wrap justify-end gap-2">
              {ready &&
                reply.choices
                  .filter((item) => !actions.includes(item.command))
                  .map((item) => (
                    <Button key={item.command} variant="secondary" disabled={busy} onClick={() => run(item.command)}>
                      {item.label}
                    </Button>
                  ))}
              {ready && (
                <Button
                  variant="secondary"
                  onClick={() =>
                    void navigator.clipboard
                      .writeText(reply.text)
                      .catch(() => setFailure(t("Could not copy the plan.")))
                  }
                >
                  {t("Copy")}
                </Button>
              )}
              <Button
                variant={step === "fresh" ? "secondary" : "primary"}
                disabled={busy}
                onClick={ready ? close : back}
              >
                {ready ? t("Done") : t("Back")}
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
