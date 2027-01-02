import { Button } from "@rokartur/ui/button";
import { MenuItem } from "@rokartur/ui/menu";
import { useQuery, useMutation } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { ApprovalActions } from "./approval-actions";
import { withoutNote } from "./approval-options";
import type { ChildApproval_Serialize as ChildApproval } from "./bindings";
import { useTranslation } from "./internationalization";
import { answer } from "./ipc";
import { platformContext } from "./keys-context";
import { connected, onEveryRecord } from "./live";
import { approvalsKey, childApprovals } from "./permission-feedback";
import type { Row } from "./thread";

const changes = new Set([
  "permission",
  "answered",
  "turn_end",
  "replay",
  "link",
  "transfer_changed",
  "title",
  "handoff",
]);

function Feedback({
  item,
  parent,
  refresh,
  close,
}: {
  item: ChildApproval;
  parent: string;
  refresh: () => void;
  close: () => void;
}) {
  const t = useTranslation();
  const [text, setText] = useState("");
  const send = useMutation({
    mutationFn: async (comment: string) =>
      invoke("reject_with_feedback", { parent, child: item.child, token: item.token, text: comment }),
    retry: false,
    onSettled: refresh,
  });
  const pending = send.isPending || send.isSuccess;
  const decline = () => {
    if (!pending && text.trim()) send.mutate(text.trim());
  };
  return (
    <div className="flex flex-col gap-1">
      <div className="flex flex-wrap items-center gap-2">
        <textarea
          className="min-w-40 flex-1 resize-y rounded-md border border-border bg-transparent px-2 py-1.5"
          rows={1}
          autoFocus
          aria-label={t("Feedback for {name}", { name: item.name })}
          placeholder={t("Explain why Claude should not do this…")}
          disabled={pending}
          value={text}
          onChange={(event) => setText(event.currentTarget.value)}
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return;
            if (event.key === "Escape") {
              event.stopPropagation();
              event.preventDefault();
              return close();
            }
            if (event.key !== "Enter" || event.shiftKey) return;
            event.stopPropagation();
            event.preventDefault();
            if (!event.repeat) decline();
          }}
        />
        <Button size="sm" variant="ghost" disabled={pending} onClick={close}>
          {t("Back")}
        </Button>
        <Button size="sm" variant="secondary" disabled={pending || !text.trim()} onClick={decline}>
          {t("Decline with feedback")}
        </Button>
      </div>
      {send.error && (
        <p role="alert" className="text-danger wrap-anywhere">
          {String(send.error)}
        </p>
      )}
    </div>
  );
}

function Approval({
  name,
  title,
  options,
  command,
  submit,
  onOpen,
  feedback,
}: {
  name: string;
  title: string;
  options: ChildApproval["options"];
  command?: string | null;
  submit: (option: string) => Promise<unknown>;
  /** Shows the subagent's own thread; without it the name is only a name. */
  onOpen?: () => void;
  /** Where the agent reads words with a refusal: their field, closed with `close`. */
  feedback?: (close: () => void) => React.ReactNode;
}) {
  const t = useTranslation();
  const action = useMutation({ mutationFn: submit, retry: false });
  const [writing, setWriting] = useState(false);
  const [before, after] = t("Approval needed from {name}", { name: "\0" }).split("\0");
  return (
    <div
      data-consent=""
      role="group"
      aria-label={name + " · " + title}
      className="flex shrink-0 flex-col gap-2 rounded-control border border-border bg-background p-3 text-xs"
    >
      <p className="font-medium wrap-anywhere">
        {before}
        {onOpen ? (
          <button type="button" onClick={onOpen} className="text-start underline-offset-2 hover:underline">
            <bdi>{name}</bdi>
          </button>
        ) : (
          <bdi>{name}</bdi>
        )}
        {after}
      </p>
      {command && (
        <pre dir="ltr" className="max-h-28 overflow-auto font-mono whitespace-pre-wrap wrap-anywhere select-text">
          {command}
        </pre>
      )}
      {command !== title && <p className="text-secondary select-text wrap-anywhere">{title}</p>}
      {writing && feedback ? (
        feedback(() => setWriting(false))
      ) : (
        <ApprovalActions
          options={options}
          disabled={action.isPending || action.isSuccess}
          onChoose={(option) => action.mutate(option)}
          extra={feedback && <MenuItem onSelect={() => setWriting(true)}>{t("Decline with feedback")}</MenuItem>}
        />
      )}
      {action.error && (
        <p role="alert" className="text-danger wrap-anywhere">
          {String(action.error)}
        </p>
      )}
    </div>
  );
}

/** What subagents ask to do, over the composer. Only a click answers it, never an Enter in the parent's draft. */
export function ChildApprovals({
  parent,
  rows,
  open,
  onOpen,
}: {
  parent: string;
  rows?: readonly Row[];
  open?: Row;
  onOpen?: (child: string, name: string) => void;
}) {
  const t = useTranslation();
  const desktop = platformContext().isDesktop;
  const { data, refetch, isError } = useQuery({
    queryKey: approvalsKey(parent),
    enabled: desktop,
    retry: false,
    gcTime: 0,
    queryFn: async () => {
      await connected();
      return childApprovals(parent);
    },
    refetchInterval: (query) => (query.state.data?.length ? 5000 : false),
  });
  useEffect(() => {
    if (!desktop) return;
    return onEveryRecord((batch) => {
      if (batch.some(({ event }) => changes.has(event.type))) void refetch();
    });
  }, [desktop, refetch]);
  const footer = open && rows?.findLast((row) => row.kind === "footer" && row.ended === null);
  const inline =
    footer?.kind === "footer"
      ? rows
          ?.slice(footer.start)
          .filter(
            (row): row is Extract<Row, { kind: "permission" }> =>
              row.kind === "permission" && row.answer === null && !!row.subagent && row.id !== open?.id,
          )
      : undefined;
  const children = isError ? undefined : data?.filter((item) => item.child !== parent);
  if (!children?.length && !inline?.length) return null;
  return (
    <section
      aria-label={t("Subagent approvals")}
      className="flex max-h-80 shrink-0 flex-col gap-2 overflow-y-auto overscroll-contain"
    >
      {children?.map((item) => (
        <Approval
          key={item.token}
          {...item}
          options={withoutNote(item.options)}
          onOpen={onOpen && (() => onOpen(item.child, item.name))}
          submit={async (option) => {
            try {
              await invoke("answer_child_approval", { parent, child: item.child, token: item.token, option });
            } finally {
              void refetch();
            }
          }}
          feedback={
            item.feedback
              ? (close) => <Feedback parent={parent} item={item} refresh={() => void refetch()} close={close} />
              : undefined
          }
        />
      ))}
      {inline?.map((item) => (
        <Approval
          key={"inline-" + item.id}
          name={item.subagent!}
          title={item.title}
          options={withoutNote(item.options)}
          submit={(optionId) => answer(parent, item.request, { outcome: { outcome: "selected", optionId } })}
        />
      ))}
    </section>
  );
}
