import { Button } from "@rokartur/ui/button";
import {
  EmptyStateActions,
  EmptyStateBody,
  EmptyStateDescription,
  EmptyStateRoot,
  EmptyStateTitle,
} from "@rokartur/ui/empty-state";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useLayoutEffect, useRef, type ReactNode } from "react";
import type { ToolbarIcon } from "../icons";
import { ToolbarGlyph } from "./icon";
import { useTranslation } from "./internationalization";
import type { CommandId } from "./keys";
import { COLLAPSE_WIDTH, SIDEBAR_WIDTH, type SidePanel } from "./navigation";
import { Tip } from "./tooltip";

export function Tool({
  label,
  title,
  icon,
  command,
  onClick,
  pressed,
  disabled,
  small,
}: {
  label: string;
  title?: string;
  icon: ToolbarIcon;
  /** The command it runs, whose key its tooltip shows. */
  command?: CommandId;
  onClick?: React.MouseEventHandler<HTMLButtonElement>;
  pressed?: boolean;
  disabled?: boolean;
  small?: boolean;
}) {
  return (
    <Tip label={title ?? label} command={command}>
      <button
        type="button"
        className="window-tool"
        aria-label={label}
        aria-pressed={pressed}
        disabled={disabled || !onClick}
        onClick={onClick}
      >
        <ToolbarGlyph name={icon} className={small ? "size-3.5" : "size-4"} />
      </button>
    </Tip>
  );
}

export function HeaderControls({
  panel,
  back,
  forward,
  children,
}: {
  panel: SidePanel;
  back?: () => void;
  forward?: () => void;
  children: ReactNode;
}) {
  return (
    <div className="sidebar-header" data-tauri-drag-region="deep">
      <Tool label="Toggle main sidebar" icon="panel-left-close" command="ade::ToggleSidebar" onClick={panel.toggle} />
      {/* The window's title bar has them on a wide window. */}
      {panel.compact && <HistoryControls back={back} forward={forward} />}
      {children}
    </div>
  );
}

export function HistoryControls({ back, forward }: { back?: () => void; forward?: () => void }) {
  const t = useTranslation();
  return (
    <div className="window-history">
      <Tool small label={t("Go back")} icon="arrow-left" command="ade::GoBack" onClick={back} />
      <Tool small label="Go forward" icon="arrow-right" command="ade::GoForward" onClick={forward} />
    </div>
  );
}

// Keep the rail mounted while the panel hides so pointer capture survives crossing the threshold.
export function ResizeRail({ panel }: { panel: SidePanel }) {
  const t = useTranslation();
  const drag = useRef<{ id: number; x: number; width: number; open: boolean } | null>(null);
  const { previewDesktop } = panel;
  useLayoutEffect(() => {
    const cancel = () => {
      if (!drag.current) return;
      panel.setWidth(drag.current.width, false);
      drag.current = null;
      previewDesktop(undefined);
    };
    window.addEventListener("blur", cancel);
    return () => {
      window.removeEventListener("blur", cancel);
      cancel();
    };
  }, [previewDesktop, panel.setWidth]);
  return (
    <button
      type="button"
      className="sidebar-rail"
      aria-label={panel.shown ? t("Resize Sidebar") : t("Restore sidebar")}
      title={panel.shown ? t("Drag to resize. Double-click to reset.") : t("Click or drag to restore the sidebar.")}
      onDoubleClick={() => panel.setWidth(SIDEBAR_WIDTH)}
      onClick={(event) => {
        if (!panel.shown && event.detail === 0) panel.toggle();
      }}
      onPointerDown={(event) => {
        if (event.button !== 0 || drag.current) return;
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = { id: event.pointerId, x: event.clientX, width: panel.width, open: panel.shown };
      }}
      onPointerMove={(event) => {
        const start = drag.current;
        if (!start || start.id !== event.pointerId) return;
        const width = (start.open ? start.width : 0) + event.clientX - start.x;
        const show = width >= (start.open ? COLLAPSE_WIDTH : 48);
        previewDesktop(show);
        panel.setWidth(show ? width : start.width, false);
      }}
      onPointerUp={(event) => {
        const start = drag.current;
        if (!start || start.id !== event.pointerId) return;
        drag.current = null;
        const delta = event.clientX - start.x;
        const width = (start.open ? start.width : 0) + delta;
        const click = !start.open && Math.abs(delta) < 4;
        const show = click || width >= (start.open ? COLLAPSE_WIDTH : 48);
        panel.setWidth(show && !click ? width : start.width);
        previewDesktop(undefined);
        if (show !== start.open) panel.toggle();
      }}
      onLostPointerCapture={(event) => {
        if (drag.current?.id !== event.pointerId) return;
        panel.setWidth(drag.current.width, false);
        drag.current = null;
        previewDesktop(undefined);
      }}
      onKeyDown={(event) => {
        if (!panel.shown) return;
        if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
          event.preventDefault();
          panel.setWidth(panel.width + (event.key === "ArrowLeft" ? -1 : 1) * (event.shiftKey ? 1 : 16));
        }
        if (event.key === "Home" || event.key === "Enter") panel.setWidth(SIDEBAR_WIDTH);
      }}
    />
  );
}

/** Keep the same panel when moving between overlay and desktop. */
export function SidebarSurface({ panel, children }: { panel: SidePanel; children: ReactNode }) {
  const t = useTranslation();
  const ref = useRef<HTMLDivElement>(null);
  const overlay = panel.compact && panel.shown;
  useHotkey("Escape", () => panel.closeMobile(), {
    // A global Escape yields to the dialog it is meant to close. Bind to the drawer itself.
    target: ref,
    enabled: overlay,
    ignoreInputs: false,
    conflictBehavior: "allow",
  });
  const wasOpen = useRef(false);
  useLayoutEffect(() => {
    if (overlay) ref.current?.focus({ preventScroll: true });
    else if (
      wasOpen.current &&
      (document.activeElement === document.body || ref.current?.contains(document.activeElement))
    ) {
      // The title bar becomes focusable only after React removes inert.
      // Selecting a conversation transfers focus to its editor when it loads.
      document
        .querySelector<HTMLElement>('.window-titlebar [aria-label="Toggle main sidebar"]')
        ?.focus({ preventScroll: true });
    }
    wasOpen.current = overlay;
  }, [overlay]);
  return (
    <div
      ref={ref}
      hidden={!panel.shown}
      inert={!panel.shown}
      tabIndex={overlay ? -1 : undefined}
      role={overlay ? "dialog" : undefined}
      aria-modal={overlay || undefined}
      aria-label={overlay ? t("Threads") : undefined}
      className={panel.compact ? "sidebar-overlay" : "sidebar-surface"}
      onPointerDown={(event) => {
        if (overlay && event.target === event.currentTarget) panel.closeMobile();
      }}
    >
      {children}
    </div>
  );
}

export function NoActiveThreadState() {
  const t = useTranslation();
  return (
    <EmptyStateRoot aria-label={t("No active thread")} className="w-full max-w-lg px-8 py-12">
      <EmptyStateBody>
        <EmptyStateTitle>Pick a thread to continue</EmptyStateTitle>
        <EmptyStateDescription>Select an existing thread or create a new one to get started.</EmptyStateDescription>
      </EmptyStateBody>
    </EmptyStateRoot>
  );
}

export function NoProjects({ start, add }: { start: () => void; add: () => void }) {
  const t = useTranslation();
  return (
    <EmptyStateRoot aria-label={t("Home")} className="home-empty">
      <EmptyStateBody>
        <EmptyStateTitle className="home-title">{t("What should we work on?")}</EmptyStateTitle>
        <EmptyStateDescription className="home-description">
          {t("Add a project, or start without one.")}
        </EmptyStateDescription>
      </EmptyStateBody>
      <EmptyStateActions className="home-actions">
        <Button size="sm" onClick={add} className="home-primary">
          <ToolbarGlyph name="plus" />
          {t("Add project")}
        </Button>
        <Button size="sm" variant="secondary" onClick={start} className="home-secondary">
          <ToolbarGlyph name="message-square-dashed" />
          {t("Start without a project")}
        </Button>
      </EmptyStateActions>
    </EmptyStateRoot>
  );
}
