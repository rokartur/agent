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
import { NightSky } from "./night-sky";
import type { SidePanel } from "./navigation";

export function Tool({
  label,
  title,
  icon,
  onClick,
  pressed,
  disabled,
  small,
}: {
  label: string;
  title?: string;
  icon: ToolbarIcon;
  onClick?: () => void;
  pressed?: boolean;
  disabled?: boolean;
  small?: boolean;
}) {
  return (
    <button
      type="button"
      className="window-tool"
      aria-label={label}
      aria-pressed={pressed}
      title={title ?? label}
      disabled={disabled || !onClick}
      onClick={onClick}
    >
      <ToolbarGlyph name={icon} className={small ? "size-3.5" : "size-4"} />
    </button>
  );
}

export function HeaderControls({
  panel,
  back,
  forward,
}: {
  panel: SidePanel;
  back?: () => void;
  forward?: () => void;
}) {
  return (
    <div className="sidebar-header" data-tauri-drag-region>
      <div className="night-sky" aria-hidden>
        <NightSky />
      </div>
      <Tool label="Toggle main sidebar" icon="panel-left-close" onClick={panel.toggle} />
      <span className="window-name" data-tauri-drag-region>
        Agent
      </span>
      <div className="window-history">
        <Tool small label="Go back" icon="arrow-left" onClick={back} />
        <Tool small label="Go forward" icon="arrow-right" onClick={forward} />
      </div>
    </div>
  );
}

export function ResizeRail({ panel }: { panel: SidePanel }) {
  const offset = useRef<number | null>(null);
  return (
    <button
      type="button"
      className="sidebar-rail"
      aria-label="Resize Sidebar"
      title="Drag to resize. Double-click to reset."
      onDoubleClick={() => panel.setWidth(256)}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        offset.current = event.clientX - panel.width;
      }}
      onPointerMove={(event) => {
        if (offset.current !== null) panel.setWidth(event.clientX - offset.current, false);
      }}
      onPointerUp={(event) => {
        if (offset.current !== null) panel.setWidth(event.clientX - offset.current);
        offset.current = null;
      }}
      onLostPointerCapture={() => {
        offset.current = null;
      }}
      onKeyDown={(event) => {
        if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
          event.preventDefault();
          panel.setWidth(panel.width + (event.key === "ArrowLeft" ? -1 : 1) * (event.shiftKey ? 1 : 16));
        }
        if (event.key === "Home" || event.key === "Enter") panel.setWidth(256);
      }}
    />
  );
}

/** Keep the same panel and search state when moving between overlay and desktop. */
export function SidebarSurface({ panel, children }: { panel: SidePanel; children: ReactNode }) {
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
    if (overlay) ref.current?.querySelector("input")?.focus();
    else if (
      wasOpen.current &&
      (document.activeElement === document.body || ref.current?.contains(document.activeElement))
    ) {
      // CEF can leave the hidden search input focused until the next layout.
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
      role={overlay ? "dialog" : undefined}
      aria-modal={overlay || undefined}
      aria-label={overlay ? "Threads" : undefined}
      className={overlay ? "sidebar-overlay" : "sidebar-surface"}
      onPointerDown={(event) => {
        if (overlay && event.target === event.currentTarget) panel.closeMobile();
      }}
    >
      {children}
    </div>
  );
}

export function NoProjects({ start, add }: { start: () => void; add: () => void }) {
  return (
    <EmptyStateRoot aria-label="Home" className="home-empty">
      <EmptyStateBody>
        <EmptyStateTitle className="home-title">What should we work on?</EmptyStateTitle>
        <EmptyStateDescription className="home-description">Add a project, or start without one.</EmptyStateDescription>
      </EmptyStateBody>
      <EmptyStateActions className="home-actions">
        <Button size="sm" onClick={add} className="home-primary">
          <ToolbarGlyph name="plus" />
          Add project
        </Button>
        <Button size="sm" variant="secondary" onClick={start} className="home-secondary">
          <ToolbarGlyph name="message-square-dashed" />
          Start without a project
        </Button>
      </EmptyStateActions>
    </EmptyStateRoot>
  );
}
