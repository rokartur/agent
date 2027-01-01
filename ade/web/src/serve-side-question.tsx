import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "./internationalization";
import { sessionAction, type SessionReply } from "./ipc";
import { panelCancel } from "./panel-keys";
import { composing } from "./keys";
import { PanelText } from "./panel-text";

type Question = { id: string; text: string; answer?: SessionReply; error?: string };

/** /btw has its own request lifetime. It never submits a prompt to the main conversation. */
export function useServeSideQuestion(id: string, insert: (draft: string) => void, report: (error: unknown) => void) {
  const t = useTranslation();
  const [shown, show] = useState<Question | null>(null);
  const active = useRef<Question | null>(null);
  const revision = useRef(0);
  useLayoutEffect(
    () => () => {
      revision.current++;
      if (active.current?.id !== id) return;
      active.current = null;
      void sessionAction(id, "command", "/btw cancel").catch(() => {
        // Leaving a disconnected session already drops its private conversation on the host.
      });
    },
    [id],
  );

  const close = () => {
    const current = ++revision.current;
    active.current = null;
    show(null);
    void sessionAction(id, "command", "/btw cancel").catch((error: unknown) => {
      if (revision.current === current) report(error);
    });
  };
  const send = async (command: string) => {
    const request: Question = { id, text: command.replace(/^\/btw(?:\s+follow)?\s*/u, "") };
    revision.current++;
    active.current = request;
    show(request);
    try {
      const answer = await sessionAction(id, "command", command);
      if (active.current !== request) return;
      if (command === "/btw insert" && answer.draft !== null) {
        insert(answer.draft);
        close();
        return;
      }
      show({ ...request, answer });
    } catch (error) {
      if (active.current === request) show({ ...request, error: String(error) });
    }
  };
  return {
    handle(text: string) {
      const command = text.trim();
      if (command !== "/btw" && !command.startsWith("/btw ")) return false;
      if (command === "/btw cancel") close();
      else void send(command);
      return true;
    },
    dialog: shown?.id === id && (
      <SideQuestion
        question={shown}
        send={send}
        close={close}
        interrupt={() => {
          const current = ++revision.current;
          active.current = null;
          show({ ...shown, error: t("Side question interrupted.") });
          void sessionAction(id, "command", "/btw cancel").catch((error) => {
            if (revision.current === current) show({ ...shown, error: String(error) });
          });
        }}
      />
    ),
  };
}

function SideQuestion({
  question,
  interrupt,
  send,
  close,
}: {
  question: Question;
  interrupt: () => void;
  send: (text: string) => Promise<void>;
  close: () => void;
}) {
  const t = useTranslation();
  const { answer, error } = question;
  const [follow, edit] = useState("");
  const history = useRef<HTMLPreElement>(null);
  const waiting = !answer && !error;
  const insert = answer?.choices.find((choice) => choice.command === "/btw insert");
  const canFollow = answer?.choices.some((choice) => choice.command === "/btw cancel");
  const ask = () => {
    if (waiting || !follow.trim()) return;
    void send(canFollow ? "/btw follow " + follow.trim() : "/btw " + follow.trim());
    edit("");
  };
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) close();
      }}
    >
      <DialogPopup
        size="xl"
        data-side-question=""
        // Ask turns primary once something is typed: Return outside the field must not send it.
        data-no-default={follow.trim() ? "" : undefined}
        onKeyDownCapture={(event) => {
          if (composing(event.nativeEvent) || event.defaultPrevented) return;
          if (panelCancel(event.nativeEvent)) {
            event.preventDefault();
            event.stopPropagation();
            if (!event.repeat) {
              if (waiting) interrupt();
              else close();
            }
            return;
          }
          if (event.metaKey || event.altKey || event.ctrlKey || event.shiftKey) return;
          if (event.key === "Tab" && insert && !waiting) {
            event.preventDefault();
            if (!event.repeat) void send(insert.command);
            return;
          }
          const node = history.current;
          if (node && ["ArrowUp", "ArrowDown", "PageUp", "PageDown"].includes(event.key)) {
            event.preventDefault();
            node.scrollTop +=
              (event.key.endsWith("Up") ? -1 : 1) * (event.key.startsWith("Page") ? node.clientHeight : 20);
          }
        }}
      >
        <DialogHeader title="/btw" description={t("This side question stays out of the main conversation.")} />
        <DialogBody>
          <div className="flex max-h-[72vh] flex-col gap-3 text-sm">
            {(answer?.text || question.text) && (
              <pre
                ref={history}
                tabIndex={0}
                className="min-h-8 shrink overflow-auto font-mono text-xs leading-5 break-words whitespace-pre-wrap select-text"
              >
                <PanelText session={question.id} text={answer?.text ?? question.text} />
              </pre>
            )}
            {waiting && <p role="status">{t("Waiting for Agent…")}</p>}
            {error && (
              <p role="alert" className="break-words text-danger">
                {error}
              </p>
            )}
            {!waiting && (
              <div className="flex items-center gap-2">
                <div className="min-w-0 flex-1">
                  <Input
                    label={canFollow ? t("Ask a follow-up") : t("Ask a side question")}
                    hideLabel
                    placeholder={canFollow ? t("Ask a follow-up") : t("Ask a side question")}
                    value={follow}
                    onChange={(event) => edit(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key !== "Enter" || event.repeat || composing(event.nativeEvent)) return;
                      event.preventDefault();
                      ask();
                    }}
                  />
                </div>
                <Button variant={follow.trim() ? "primary" : "secondary"} disabled={!follow.trim()} onClick={ask}>
                  {t("Ask")}
                </Button>
              </div>
            )}
            <div className="flex flex-wrap justify-end gap-2">
              {insert && (
                <Button size="sm" variant="secondary" onClick={() => void send(insert.command)}>
                  {insert.label}
                </Button>
              )}
              <Button size="sm" variant={!waiting && follow.trim() ? "secondary" : "primary"} onClick={close}>
                {waiting ? t("Cancel") : t("Done")}
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
