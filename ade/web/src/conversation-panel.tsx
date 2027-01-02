import { useEffect, useState } from "react";
import type { ForgeKind } from "./forge-ipc";
import { LinkedPanel } from "./forge-linked-panel";
import { ForgePage } from "./forge-page";
import { setTabItem, type ForgeItemRef } from "./forge-tab-item";
import { tabKey } from "./layout";
import type { SessionInfo, Tab } from "./ipc";
import { SubagentsPanel } from "./subagents-panel";

interface Props {
  request?: { call: string; automatic: boolean };
  linked?: { kind: ForgeKind; number: number };
  tab: Extract<Tab, { kind: "pull_request" | "linked_items" | "subagents" }>;
  session: SessionInfo;
  active: boolean;
  close?: () => void;
  openSession?: (id: string) => void;
  openBeside?: (id: string) => void;
  beside?: readonly string[];
  /** Puts a task for the agent in the session's composer. */
  handOff?: (session: string, text: string) => void;
}

export default function ConversationPanel({
  tab,
  session,
  active,
  close,
  openSession,
  openBeside,
  beside,
  request,
  linked,
  handOff,
}: Props) {
  const { kind } = tab;
  const [detail, setDetail] = useState<{ kind: ForgeKind; number: number } | undefined>(
    kind === "linked_items" ? linked : undefined,
  );
  useEffect(() => {
    if (kind === "linked_items" && linked) setDetail(linked);
  }, [kind, linked]);
  const id = tabKey(tab);
  const name = (item?: ForgeItemRef) => setTabItem(id, item);
  useEffect(() => () => setTabItem(id, undefined), [id, detail]);
  if (kind === "subagents")
    return active ? (
      <SubagentsPanel
        key={session.id}
        id={session.id}
        request={request}
        openSession={openSession}
        openBeside={openBeside}
        beside={beside}
      />
    ) : null;
  if (kind === "linked_items" && !detail)
    return <LinkedPanel session={session.id} open={(kind, number) => setDetail({ kind, number })} />;
  return (
    <div className="flex h-full flex-col">
      <ForgePage
        key={detail ? `${detail.kind}-${detail.number}` : kind}
        session={session.id}
        project={session.project}
        openSession={openSession}
        kind={detail?.kind ?? "pull_requests"}
        initialNumber={detail?.number}
        historyKey={kind === "pull_request" ? tab : undefined}
        active={active}
        single={!!detail}
        handOff={handOff}
        onAlone={name}
        close={() => (detail ? setDetail(undefined) : close?.())}
      />
    </div>
  );
}
