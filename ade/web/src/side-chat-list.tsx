// A session's place among forks and side chats, for its thread details: the session it was made from, and the side
// chats and forks made from it. A side chat is not a row of the sidebar, so this is where a closed one is found
// again. T3 Code's thread details list them the same way.
import { useQuery } from "@tanstack/react-query";
import type { MouseEvent } from "react";
import type { IconName } from "../icons";
import { Icon } from "./icon";
import { RELATIONS_KEY, openTargetFor, type Opener } from "./side-chat-actions";
import type { Related, Relations } from "./side-chat-bindings";
import { branchRelations } from "./side-chat-ipc";
import { TEXT, titleOf, type SideThreadOpenTarget } from "./side-chat-model";
import { ContextLink } from "./side-chat-pane";

/** Where a row opens: a side chat by the device's choice, a fork in the main view; the other place when asked. */
export function rowTarget(related: Pick<Related, "kind">, at: Opener | undefined, panelAvailable: boolean) {
  return related.kind === "side" ? openTargetFor(at, panelAvailable) : openTargetFor(at, panelAvailable, "main");
}

function Row({ related, icon, onOpen }: { related: Related; icon: IconName; onOpen: (at: Opener) => void }) {
  const title = titleOf(related);
  const open = (event: MouseEvent) => {
    event.preventDefault();
    onOpen(event);
  };
  return (
    <li>
      <button
        type="button"
        className="thread-action w-full"
        title={title}
        data-branch={related.id}
        onClick={open}
        // The middle button opens it in the other place, as Cmd or Ctrl with the click does.
        onAuxClick={(event) => {
          if (event.button === 1) open(event);
        }}
      >
        <Icon name={icon} className="size-4" />
        <span className="min-w-0 flex-1 truncate text-left">{title}</span>
        {related.archived && <span className="flex-none text-xs text-secondary">Archived</span>}
      </button>
    </li>
  );
}

function Group({
  label,
  icon,
  rows,
  onOpen,
}: {
  label: string;
  icon: IconName;
  rows: readonly Related[];
  onOpen: (related: Related, at: Opener) => void;
}) {
  if (rows.length === 0) return null;
  return (
    <section aria-label={label} className="flex flex-col">
      <h3 className="px-2 pt-2 pb-1 text-xs font-medium text-secondary">
        {label} <span className="font-normal">{rows.length}</span>
      </h3>
      <ul className="flex flex-col">
        {rows.map((related) => (
          <Row key={related.id} related={related} icon={icon} onOpen={(at) => onOpen(related, at)} />
        ))}
      </ul>
    </section>
  );
}

/** The lists as a plain view of what the store said; nothing for a session with no source and no branches. */
export function BranchLists({
  relations,
  onOpen,
  onOpenContext,
}: {
  relations: Relations;
  onOpen: (related: Related, at: Opener) => void;
  onOpenContext: (id: string, at: Opener) => void;
}) {
  const { context, side_chats: sideChats, forks } = relations;
  if (!context && sideChats.length === 0 && forks.length === 0) return null;
  return (
    <div className="flex flex-col" data-branches>
      {context && (
        <div className="flex px-2 py-1">
          <ContextLink context={context} onOpen={onOpenContext} />
        </div>
      )}
      <Group label={TEXT.sideChats} icon="message-circle" rows={sideChats} onOpen={onOpen} />
      <Group label={TEXT.forks} icon="git-branch" rows={forks} onOpen={onOpen} />
    </div>
  );
}

export type SideChatListProps = {
  /** The session whose details these are. */
  session: string;
  /** This window can show a session beside the thread. */
  panelAvailable: boolean;
  /** Shows session `id` beside the thread or in its place. */
  onOpen: (id: string, target: SideThreadOpenTarget) => void;
};

/** "Side chats" and "Forks" of `session`, and the link back to the session it came from. */
export function SideChatList({ session, panelAvailable, onOpen }: SideChatListProps) {
  const relations = useQuery({ queryKey: [RELATIONS_KEY, session], queryFn: () => branchRelations(session) });
  if (!relations.data) return null;
  return (
    <BranchLists
      relations={relations.data}
      onOpen={(related, at) => onOpen(related.id, rowTarget(related, at, panelAvailable))}
      // The source is a thread of its own: it shows in the main view unless the click asks for the panel.
      onOpenContext={(id, at) => onOpen(id, openTargetFor(at, panelAvailable, "main"))}
    />
  );
}
