import { cn } from "cn";
import { useId, useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import "./activity-pill.css";
import { Icon } from "./icon";

/** One thing that goes on in the thread: a label, a detail beside it, and content that unfolds. */
export function ActivityPill({
  icon,
  iconClass = "text-muted",
  label,
  detail,
  children,
  defaultOpen = false,
  fixed = false,
  wide = false,
  drops = false,
  open: shown,
  onToggle,
}: {
  icon?: IconName;
  iconClass?: string;
  label: string;
  detail?: ReactNode;
  children?: ReactNode;
  defaultOpen?: boolean;
  /** The content waits for an answer: it cannot be folded away. */
  fixed?: boolean;
  wide?: boolean;
  /** At the top of the thread: the content opens under the label. */
  drops?: boolean;
  /** With `onToggle`, the caller keeps whether it is open. */
  open?: boolean;
  onToggle?: () => void;
}) {
  const panel = useId();
  const [unfolded, setUnfolded] = useState(defaultOpen);
  const open = !!children && (fixed || (shown ?? unfolded));
  const summary = (
    <>
      {icon && <Icon name={icon} className={cn("size-3.5", iconClass)} />}
      <span className="activity-pill-label">{label}</span>
      {detail && <span className="activity-pill-detail">{detail}</span>}
    </>
  );
  const content = children && (
    <div id={panel} hidden={!open} className="activity-pill-panel">
      {children}
    </div>
  );
  return (
    <div
      className="activity-pill"
      data-open={open ? "" : undefined}
      data-wide={wide ? "" : undefined}
      data-drops={drops ? "" : undefined}
    >
      {!drops && content}
      {children && !fixed ? (
        <button
          type="button"
          data-status-line=""
          aria-expanded={open}
          aria-controls={panel}
          className="activity-pill-summary"
          onClick={onToggle ?? (() => setUnfolded(!unfolded))}
        >
          {summary}
          <Icon
            name="chevron-down"
            className={cn(
              "size-3 text-muted transition-[rotate] duration-(--duration-standard) ease-spring",
              open === drops && "rotate-180",
            )}
          />
        </button>
      ) : (
        <div data-status-line="" className="activity-pill-summary">
          {summary}
        </div>
      )}
      {drops && content}
    </div>
  );
}
