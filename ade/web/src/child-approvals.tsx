import { withoutNote } from "./permission-keys";
import { Button } from "@rokartur/ui/button";
import { useQuery, useMutation } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState, type ReactNode } from "react";
import type { ChildApproval_Serialize as ChildApproval } from "./bindings";
import { useTranslation } from "./internationalization";
import { answer } from "./ipc";
import { platformContext } from "./keys-context";
import { connected, onEveryRecord } from "./live";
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

function Feedback({ item, parent, refresh }: { item: ChildApproval; parent: string; refresh: () => void }) {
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
    <div data-consent="" className="flex flex-col gap-1">
      <div className="flex flex-wrap items-center gap-2">
        <textarea
          className="field min-w-40 flex-1 resize-y rounded-control border px-2.5 py-1.5 text-sm"
          rows={1}
          aria-label={t("Feedback for {name}", { name: item.name })}
          placeholder={t("Explain why Claude should not do this…")}
          disabled={pending}
          value={text}
          onChange={(event) => setText(event.currentTarget.value)}
          onKeyDown={(event) => {
            if (
              event.key !== "Enter" ||
              event.shiftKey ||
              event.nativeEvent.isComposing ||
              event.nativeEvent.keyCode === 229
            )
              return;
            event.stopPropagation();
            event.preventDefault();
            if (!event.repeat) decline();
          }}
        />
        <Button size="sm" variant="secondary" disabled={pending || !text.trim()} onClick={decline}>
          {t("Decline with feedback")}
        </Button>
      </div>
      {send.error && (
        <p role="alert" className="text-sm text-danger">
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
  children,
}: {
  children?: ReactNode;
  name: string;
  title: string;
  options: ChildApproval["options"];
  command?: string | null;
  submit: (option: string) => Promise<unknown>;
}) {
  const action = useMutation({ mutationFn: submit, retry: false });
  return (
    <div
      data-consent=""
      role="group"
      aria-label={name + " · " + title}
      className="flex flex-col gap-1 rounded-panel border border-border bg-surface p-2 text-sm"
    >
      <strong className="break-words">
        <bdi>{name}</bdi>
      </strong>
      <div className="break-words">{title}</div>
      {command && (
        <pre dir="ltr" className="max-h-28 overflow-auto rounded-md bg-surface-muted p-2 text-xs whitespace-pre-wrap">
          {command}
        </pre>
      )}
      <div className="flex flex-wrap gap-2">
        {options.map((option) => (
          <Button
            size="sm"
            key={option.id}
            variant="secondary"
            disabled={action.isPending || action.isSuccess}
            onClick={() => action.mutate(option.id)}
          >
            {option.name || option.id}
          </Button>
        ))}
      </div>
      {children}
      {action.error && (
        <p role="alert" className="text-danger">
          {String(action.error)}
        </p>
      )}
    </div>
  );
}

/** Additional approvals are click targets, never candidates for an implicit Enter in the parent's draft. */
export function ChildApprovals({ parent, rows, open }: { parent: string; rows?: readonly Row[]; open?: Row }) {
  const t = useTranslation();
  const desktop = platformContext().isDesktop;
  const { data, refetch, isError } = useQuery({
    queryKey: ["child-approvals", parent],
    enabled: desktop,
    retry: false,
    gcTime: 0,
    queryFn: async () => {
      await connected();
      return invoke<ChildApproval[]>("child_approvals", { parent, includeOwn: true });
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
  const own =
    !isError && open?.kind === "permission" && !open.subagent
      ? data?.find((item) => item.child === parent && item.feedback && item.title === open.title)
      : undefined;
  const feedback = own ? <Feedback key={own.token} parent={parent} item={own} refresh={() => void refetch()} /> : null;
  if (!children?.length && !inline?.length) return feedback;
  return (
    <>
      {feedback}
      <section
        aria-label={t("Subagent approvals")}
        className="flex max-h-[35vh] shrink-0 flex-col gap-2 overflow-y-auto overscroll-contain"
      >
        <h3 className="text-xs text-secondary">{t("Subagent approvals")}</h3>
        {children?.map((item) => (
          <Approval
            key={item.token}
            {...item}
            options={withoutNote(item.options)}
            submit={async (option) => {
              try {
                await invoke("answer_child_approval", { parent, child: item.child, token: item.token, option });
              } finally {
                void refetch();
              }
            }}
          >
            {item.feedback && <Feedback parent={parent} item={item} refresh={() => void refetch()} />}
          </Approval>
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
    </>
  );
}
