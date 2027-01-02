// The head of a side chat's thread, beside its source or in the main view: what it is, the link back to the session
// its context came from, "Add to chat", "Open in main view", "Delete side chat" and "Close side chat". T3 Code's
// `SideThreadPane.tsx`. A fork's thread shows the same link back, as "Forked from".
import { buttonClass } from "@rokartur/ui/button";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { useState, type MouseEvent, type ReactNode } from "react";
import type { IconName } from "../icons";
import { notify } from "./add-project-toasts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { ConfirmDialog } from "./sidebar-dialogs";
import {
  MENTION_KEY,
  RELATIONS_KEY,
  branchesChanged,
  closeSideChat,
  openTargetFor,
  type Opener,
} from "./side-chat-actions";
import type { Mention, Related } from "./side-chat-bindings";
import { reasonOf, type Notice } from "./side-chat-flow";
import { branchDelete, branchMention, branchRelations } from "./side-chat-ipc";
import { SIDE_CHAT_TITLE, TEXT, titleOf, type SideThreadOpenTarget } from "./side-chat-model";

/** The session a fork or a side chat was made from, as a link back to it. A deleted one is only named. */
export function ContextLink({
  context,
  onOpen,
}: {
  /** `Relations.context` of the session the link is shown in. */
  context: Related;
  onOpen: (id: string, at: Opener) => void;
}) {
  const t = useTranslation();
  const label = context.kind === "side" ? t(TEXT.contextFrom) : t(TEXT.forkedFrom);
  const title = titleOf(context, true);
  if (context.missing)
    return (
      <span className="min-w-0 truncate text-xs text-secondary">
        {label} {title}
      </span>
    );
  const open = (event: MouseEvent) => {
    event.preventDefault();
    onOpen(context.id, event);
  };
  return (
    <button
      type="button"
      className="min-w-0 truncate rounded-sm text-left text-xs text-secondary hover:text-foreground hover:underline"
      title={`${label} ${title}`}
      onClick={open}
      // The middle button opens it in the other place, as a link's would.
      onAuxClick={(event) => {
        if (event.button === 1) open(event);
      }}
    >
      {label} <span className="text-foreground">{title}</span>
    </button>
  );
}

function HeadButton({
  icon,
  label,
  hint,
  unavailable,
  onClick,
}: {
  icon: IconName;
  label: string;
  /** What the action does, or why it cannot be taken yet. */
  hint?: string;
  unavailable?: boolean;
  onClick: () => void;
}) {
  const button = (
    <button
      type="button"
      aria-label={label}
      // Not `disabled`: the reason must stay within reach of the pointer and the keyboard.
      aria-disabled={unavailable || undefined}
      title={hint ? undefined : label}
      onClick={() => {
        if (!unavailable) onClick();
      }}
      className={cn(
        buttonClass({ variant: "ghost", size: "icon-xs" }),
        "press flex-none aria-disabled:opacity-50 aria-disabled:hover:bg-transparent",
      )}
    >
      <Icon name={icon} className="size-3.5" />
    </button>
  );
  if (!hint) return button;
  return (
    <TooltipRoot>
      <TooltipTrigger>{button}</TooltipTrigger>
      <TooltipContent side="bottom">{hint}</TooltipContent>
    </TooltipRoot>
  );
}

export type SideChatHeadProps = {
  title: string;
  /** The session its context came from; none while the store has not said. */
  context: Related | null;
  /** Why "Add to chat" cannot be taken yet, or empty. The action is not shown without `onAddToChat`. */
  addToChatReason: string;
  /** Beside its source: "Open in main view" and "Close side chat" are offered. */
  inPanel: boolean;
  onOpenContext: (id: string, at: Opener) => void;
  onAddToChat?: () => void;
  onOpenInMain?: () => void;
  onDelete: () => void;
  onClose?: () => void;
  children?: ReactNode;
};

/** The head as a plain view of what the store said. */
export function SideChatHead({
  title,
  context,
  addToChatReason,
  inPanel,
  onOpenContext,
  onAddToChat,
  onOpenInMain,
  onDelete,
  onClose,
  children,
}: SideChatHeadProps) {
  const t = useTranslation();
  return (
    <header
      aria-label={t(TEXT.sideChat)}
      className="flex min-w-0 flex-none items-center gap-2 border-b border-border px-2 py-1"
    >
      <Icon name="message-circle" className="size-3.5 flex-none text-secondary" />
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-sm font-medium">{title.trim() || t(SIDE_CHAT_TITLE)}</span>
        {context && <ContextLink context={context} onOpen={onOpenContext} />}
      </div>
      {children}
      {onAddToChat && (
        <HeadButton
          icon="plus"
          label={t(TEXT.addToChat)}
          hint={addToChatReason || t(TEXT.addToChatHint)}
          unavailable={addToChatReason !== ""}
          onClick={onAddToChat}
        />
      )}
      {inPanel && onOpenInMain && <HeadButton icon="maximize" label={t(TEXT.openInMain)} onClick={onOpenInMain} />}
      <HeadButton icon="delete" label={t(TEXT.deleteSideChat)} onClick={onDelete} />
      {inPanel && onClose && <HeadButton icon="close" label={t(TEXT.closeSideChat)} onClick={onClose} />}
    </header>
  );
}

export type SideChatPaneProps = {
  /** The side chat the thread under this head shows. */
  session: string;
  /** Its title as the window knows it. */
  title?: string;
  /** Changes when the side chat's conversation does: "Add to chat" follows its first message. */
  revision?: number;
  /** The pane is beside its source, not in the main view. */
  inPanel: boolean;
  /** This window can show a session beside the thread. */
  panelAvailable: boolean;
  /** Shows session `id` beside the thread or in its place: the source from the link back, this side chat from "Open in main view". */
  onOpen: (id: string, target: SideThreadOpenTarget) => void;
  /** The pane goes away: closed, or its side chat deleted. `gone` says the session no longer exists. */
  onClose: (gone: boolean) => void;
  /** Writes the mention into the source's composer; without it "Add to chat" is not offered. */
  onAddToChat?: (mention: Mention) => void;
  notify?: (notice: Notice) => void;
};

/** The head of side chat `session`, with what the store says about it. */
export function SideChatPane({
  session,
  title = "",
  revision = 0,
  inPanel,
  panelAvailable,
  onOpen,
  onClose,
  onAddToChat,
  notify: tell = notify,
}: SideChatPaneProps) {
  const t = useTranslation();
  const client = useQueryClient();
  const relations = useQuery({
    queryKey: [RELATIONS_KEY, session],
    queryFn: () => branchRelations(session),
    retry: false,
  });
  // The store refuses the mention until the side chat has a message of its own, and says so.
  const mention = useQuery({
    queryKey: [MENTION_KEY, session, revision],
    queryFn: () => branchMention(session),
    retry: false,
    enabled: onAddToChat !== undefined,
  });
  const [confirming, confirm] = useState(false);
  if (relations.isError)
    return (
      <header className="flex-none border-b border-border px-2 py-1 text-sm text-secondary" role="status">
        {t(TEXT.deleted)}
      </header>
    );

  const close = async () => onClose(await closeSideChat(client, session));
  const remove = async () => {
    confirm(false);
    try {
      await branchDelete(session);
    } catch (error) {
      tell({ type: "error", title: t(TEXT.deleteFailed), description: reasonOf(error) });
      return;
    }
    branchesChanged(client);
    onClose(true);
  };
  const add = async () => {
    try {
      // Asked again at the click: the answer shown may be from before the side chat's last message.
      onAddToChat?.(await branchMention(session));
    } catch (error) {
      tell({ type: "error", title: t(TEXT.addToChat), description: reasonOf(error) });
    }
  };
  return (
    <>
      <SideChatHead
        title={title}
        context={relations.data?.context ?? null}
        addToChatReason={mention.isError ? reasonOf(mention.error) : mention.data ? "" : t(TEXT.addToChatEarly)}
        inPanel={inPanel}
        // The source is a thread of its own: it shows in the main view unless the click asks for the panel.
        onOpenContext={(id, at) => onOpen(id, openTargetFor(at, panelAvailable, "main"))}
        onAddToChat={onAddToChat ? () => void add() : undefined}
        onOpenInMain={() => onOpen(session, "main")}
        onDelete={() => confirm(true)}
        onClose={() => void close()}
      />
      <ConfirmDialog
        request={
          confirming
            ? {
                title: TEXT.deleteTitle,
                values: { title: title.trim() || t(SIDE_CHAT_TITLE) },
                description: TEXT.deleteDescription,
                action: "Delete",
                destructive: true,
              }
            : null
        }
        onConfirm={() => void remove()}
        onClose={() => confirm(false)}
      />
    </>
  );
}
