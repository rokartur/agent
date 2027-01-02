// One menu for every row, project, group and snooze button of the sidebar, as T3 Code 0.1.18 (6517, MIT) opens its
// thread action menu: at the pointer for a right-click, beside the row for Shift+F10 or the context-menu key (BAR-46).
// The entries come from `sidebar-model.ts` as `MenuNode`s; the one who opens the menu says what each id does.
import { createMenuController } from "@ui-sdk/react/menu";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuSeparator,
  MenuShortcut,
  MenuSub,
  MenuSubContent,
  MenuSubTrigger,
} from "@rokartur/ui/menu";
import { Fragment, useCallback, useRef, useState } from "react";
import { Icon } from "./icon";
import { useQuery } from "@tanstack/react-query";
import { canStartOnBranch } from "./sidebar-ipc";
import { useCanMarkUnread } from "./sidebar-prefs";
import type { IconName } from "../icons";
import { useTranslation } from "./internationalization";
import type { MenuNode } from "./sidebar-model";
import type { MenuAnchor } from "./sidebar-row";

/** Keep a keyboard menu against its row, shifting up just enough to expose the last action.
 * The SDK normally constrains the popup to the space below the element, even on a short screen.
 * Row menus have 4 px padding, a 1 px border, 28 px items and 1 px separators with 4 px margins. */
export function rowMenuPoint(row: Element, items: MenuNode[]) {
  const { left, bottom } = row.getBoundingClientRect();
  const height = items.reduce((sum, item) => sum + 28 + (item.separatorBefore ? 9 : 0), 10);
  return { x: left, y: Math.max(4, Math.min(bottom, row.ownerDocument.documentElement.clientHeight - height - 4)) };
}

export type MenuRequest = {
  /** What the menu acts on, for screen readers: "A thread", "repo project". */
  label: string;
  items: MenuNode[];
  unreadTarget?: string;
  checkout?: { source: string; branch: string };
  run: (id: string) => void;
};

export type SidebarMenuController = ReturnType<typeof createMenuController<MenuRequest>>;

/**
 * The sidebar's menu: its controller, and `open` for a request at a point or beside an element. Focus goes back to
 * `returnTo`, else to the element it opened beside; one opened at a point leaves it where it was.
 */
export function useSidebarMenu() {
  const [controller] = useState(() => createMenuController<MenuRequest>());
  const anchor = useRef<Element | null>(null);
  const open = useCallback(
    (request: MenuRequest, at: MenuAnchor, returnTo?: Element | null) => {
      anchor.current = returnTo ?? (at instanceof Element ? at : null);
      void controller.open({ payload: request, anchor: at });
    },
    [controller],
  );
  return { controller, open, anchor };
}

export function SidebarMenu({
  controller,
  anchor,
  container,
  threadTitle = false,
}: {
  threadTitle?: boolean;
  controller: SidebarMenuController;
  anchor: { current: Element | null };
  /** Where the menu is drawn; in place without it. */
  container?: Element;
}) {
  return (
    <Menu controller={controller} onAction={(value) => controller.getPayload()?.run(value)}>
      <MenuContent
        className="sb-menu"
        sideOffset={0}
        collisionPadding={threadTitle ? 12 : 4}
        container={container}
        // A keyboard-opened menu gives focus back to its row; one opened at the pointer leaves it where it was.
        finalFocus={() => (anchor.current instanceof HTMLElement && anchor.current.isConnected ? anchor.current : null)}
      >
        {(state: { payload?: unknown }) => {
          const request = state.payload as MenuRequest | undefined;
          return request ? <RequestedItems request={request} threadTitle={threadTitle} /> : null;
        }}
      </MenuContent>
    </Menu>
  );
}

function RequestedItems({ request, threadTitle }: { request: MenuRequest; threadTitle: boolean }) {
  const check = request.items.some((item) => item.id === "mark-unread");
  const eligible = useCanMarkUnread(check ? request.unreadTarget : undefined);
  const { checkout } = request;
  const available = useQuery({
    queryKey: ["thread-checkout", checkout],
    enabled: !!checkout,
    queryFn: () => canStartOnBranch(checkout!.source, checkout!.branch),
    gcTime: 0,
    staleTime: 0,
    retry: false,
  });
  const items = request.items.filter((item) => {
    if (item.id === "mark-unread") return eligible;
    if (item.id === "new-thread-on-branch") return available.data === true && !available.isError;
    return true;
  });
  return <MenuNodes items={items} threadTitle={threadTitle} />;
}

const threadGlyphs: Readonly<Partial<Record<string, IconName>>> = {
  find: "text-search",
  popout: "square-arrow-out-up-right",
  "new-thread-on-branch": "message-square-plus",
  pin: "pin",
  unpin: "pin-off",
  settle: "circle-check",
  unsettle: "circle-check",
  snooze: "clock",
  unsnooze: "clock",
  group: "list-tree",
  groups: "list-tree",
  ungroup: "ungroup",
  rename: "pencil",
  "regenerate-title": "refresh-cw",
  "force-stop": "square",
  "mark-read": "mail-open",
  "mark-unread": "mail-open",
  "give-to-bot": "bot",
  "move-workspace": "folder",
  "continue-elsewhere": "monitor-up",
  "turn-into-project": "folder-plus",
  "auto-settle": "timer",
  "copy-thread": "message-circle",
  "copy-thread-id": "hash",
  "copy-branch": "git-branch",
  "copy-path": "folder",
  copy: "copy",
  "project-settings": "settings",
  archive: "archive",
  unarchive: "archive-restore",
  delete: "delete",
};

function ThreadGlyph({ item }: { item: MenuNode }) {
  const name = item.label === "Return to main window" ? "square-arrow-down-left" : threadGlyphs[item.id];
  if (!name) return null;
  return <Icon name={name} className={item.destructive ? "size-4 shrink-0" : "size-4 shrink-0 text-muted"} />;
}

/** Draws `MenuNode`s: a separator before a group, a submenu for children, the shortcut or time at the end. */
export function MenuNodes({ items, threadTitle = false }: { items: MenuNode[]; threadTitle?: boolean }) {
  const t = useTranslation();
  return items.map((item) => (
    <Fragment key={item.id}>
      {item.separatorBefore && <MenuSeparator />}
      {item.children?.length ? (
        <MenuSub>
          <MenuSubTrigger disabled={item.disabled}>
            {threadTitle && <ThreadGlyph item={item} />}
            {t(item.label)}
          </MenuSubTrigger>
          <MenuSubContent className="sb-menu">
            <MenuNodes items={item.children} threadTitle={threadTitle} />
          </MenuSubContent>
        </MenuSub>
      ) : (
        <MenuItem
          value={item.id}
          label={t(item.label)}
          disabled={item.disabled}
          variant={item.destructive ? "danger" : "default"}
        >
          {threadTitle && <ThreadGlyph item={item} />}
          {item.checked !== undefined && (
            <span className="sb-menu-check" aria-hidden>
              {item.checked && <Icon name="check" className="size-3.5" />}
            </span>
          )}
          <span className="sb-menu-label">{t(item.label)}</span>
          {item.detail && <MenuShortcut aria-hidden>{item.detail}</MenuShortcut>}
        </MenuItem>
      )}
    </Fragment>
  ));
}
