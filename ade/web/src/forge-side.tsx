// The item beside a list of the whole page: as wide as half the window until it is dragged, and as high as the window,
// its head in the title bar's row. After T3 Code's right panel of the pull requests page.
import { cn } from "cn";
import { useRef, useState, type ReactNode } from "react";
import { useTranslation } from "./internationalization";
import { panelLimit, MIN_PANEL_WIDTH } from "./panel-width";
import { Tool } from "./window-controls";

const KEY = "ade:forge-panel-width";
function saved() {
  try {
    return Number(localStorage.getItem(KEY)) || 0;
  } catch {
    return 0;
  }
}

/** The width of the side, as a length the title bar's row goes by as well. */
export function useSideWidth() {
  const [px, setPx] = useState(saved);
  const most = `max(${MIN_PANEL_WIDTH}px, min(70vw, 100% - 360px))`;
  const keep = (width: number) => {
    setPx(width);
    try {
      if (width) localStorage.setItem(KEY, String(width));
      else localStorage.removeItem(KEY);
    } catch {
      // A blocked store keeps the width while the page stays open.
    }
  };
  return { css: `clamp(${MIN_PANEL_WIDTH}px, ${px ? `${px}px` : "50vw"}, ${most})`, show: setPx, keep };
}

export function Side({
  label,
  head,
  width,
  maximized,
  maximize,
  close,
  children,
}: {
  label: string;
  head: ReactNode;
  width: ReturnType<typeof useSideWidth>;
  maximized: boolean;
  maximize: () => void;
  close: () => void;
  children: ReactNode;
}) {
  const t = useTranslation();
  return (
    <aside
      aria-label={label}
      className={cn(
        "z-2 flex min-h-0 flex-none flex-col bg-background",
        maximized
          ? "absolute inset-x-0 -top-(--title-height) bottom-0"
          : "relative -mt-(--title-height) border-l border-border",
      )}
      style={maximized ? undefined : { width: width.css }}
    >
      {!maximized && <Divider {...width} />}
      <header
        data-tauri-drag-region="deep"
        className="flex h-(--title-height) flex-none items-center gap-1 pr-[calc(12px+var(--window-caption))] pl-4"
      >
        <div className="flex min-w-0 flex-1 items-center gap-2 text-sm font-medium">{head}</div>
        <div className="panel-controls">
          <Tool
            side="bottom"
            label={t(maximized ? "Restore panel size" : "Maximize panel")}
            icon={maximized ? "minimize-2" : "maximize-2"}
            onClick={maximize}
            pressed={maximized}
          />
          <Tool side="bottom" label={t("Toggle right panel")} icon="panel-right" onClick={close} pressed />
        </div>
      </header>
      {children}
    </aside>
  );
}

function Divider({ show, keep }: ReturnType<typeof useSideWidth>) {
  const t = useTranslation();
  const from = useRef<{ x: number; width: number } | null>(null);
  const within = (handle: HTMLElement, width: number) => {
    const row = handle.parentElement!.parentElement!.clientWidth;
    return Math.round(Math.max(MIN_PANEL_WIDTH, Math.min(panelLimit(innerWidth, row), width)));
  };
  const widthOf = (handle: HTMLElement) => handle.parentElement!.getBoundingClientRect().width;
  return (
    <div
      role="separator"
      aria-label={t("Resize workspace panel")}
      aria-orientation="vertical"
      tabIndex={0}
      className="workspace-divider"
      onDoubleClick={() => keep(0)}
      onKeyDown={(event) => {
        const step = event.shiftKey ? 1 : 16;
        const by = { ArrowLeft: step, ArrowRight: -step }[event.key];
        if (!by) return;
        event.preventDefault();
        keep(within(event.currentTarget, widthOf(event.currentTarget) + by));
      }}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        from.current = { x: event.clientX, width: widthOf(event.currentTarget) };
      }}
      onPointerMove={(event) => {
        if (from.current) show(within(event.currentTarget, from.current.width + from.current.x - event.clientX));
      }}
      onLostPointerCapture={(event) => {
        if (from.current) keep(within(event.currentTarget, widthOf(event.currentTarget)));
        from.current = null;
      }}
    />
  );
}
