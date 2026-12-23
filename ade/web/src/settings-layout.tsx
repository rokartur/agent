// The parts every settings section is drawn with: a titled section, a rounded group of rows, a row with its title,
// description, reset and control, a control that is read-only at this scope, and the Advanced fold.
// Adapted from T3 Code, apps/web/src/components/settings/settingsLayout.tsx, SettingsGroup.tsx and
// AdvancedSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import "./settings-page.css";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { createContext, use, useId, useState, type MouseEvent, type ReactElement, type ReactNode } from "react";
import { ManagedBy } from "./managed-policy";
import { useTranslation } from "./internationalization";
import { SettingsIcon, type SettingsIconName } from "./settings-icons";

/** The row or anchor a link or a search result asked for, without `#`; empty once the page has shown it. */
export const SettingsHashContext = createContext("");
export const useSettingsHash = () => use(SettingsHashContext);

const reducedMotion = () =>
  typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches === true;

const PULSE = "settings-search-target-pulse";

/** Brings a row or a section into view, moves the focus to it and pulses its outline twice. */
export function revealSettingsTarget(target: HTMLElement) {
  const reduced = reducedMotion();
  const anchor =
    target.querySelector<HTMLElement>(":scope > [data-settings-scroll-target]") ??
    (target.tagName === "SECTION" ? (target.firstElementChild as HTMLElement | null) : null) ??
    target;
  anchor.scrollIntoView?.({ behavior: reduced ? "auto" : "smooth", block: "center" });
  if (!target.hasAttribute("tabindex")) target.setAttribute("tabindex", "-1");
  target.focus({ preventScroll: true });
  if (reduced) return;
  target.classList.remove(PULSE);
  // A second landing on the same row pulses again.
  void target.offsetWidth;
  target.classList.add(PULSE);
  target.addEventListener("blur", () => target.classList.remove(PULSE), { once: true });
}

export function SettingsSection({
  id,
  title,
  hideTitle,
  description,
  titleAction,
  headerAction,
  children,
}: {
  id?: string;
  title: ReactNode;
  /** Keeps the title for assistive tech only, for a section the page's breadcrumb already names. */
  hideTitle?: boolean;
  description?: ReactNode;
  titleAction?: ReactNode;
  headerAction?: ReactNode;
  children?: ReactNode;
}) {
  // A hidden title with nothing beside it leaves no gap over the group.
  const bare = hideTitle && !description && !titleAction && !headerAction;
  return (
    <section id={id} tabIndex={-1} className="settings-section">
      <div data-settings-scroll-target className={bare ? "settings-sr-only" : "settings-section-head"}>
        <div className="settings-section-title-line">
          <h2 className={hideTitle ? "settings-sr-only" : "settings-section-title"}>{title}</h2>
          {titleAction}
        </div>
        {headerAction && <div className="settings-section-action">{headerAction}</div>}
        {description && <p className="settings-section-description">{description}</p>}
      </div>
      {children}
    </section>
  );
}

export function SettingsGroup({ id, children }: { id?: string; children: ReactNode }) {
  return (
    <div id={id} tabIndex={id ? -1 : undefined} data-slot="settings-group" className="settings-group">
      {children}
    </div>
  );
}

export function SettingsRow({
  id,
  title,
  titleId,
  description,
  status,
  statusId,
  managed,
  reset,
  inheritance,
  quietInheritance,
  control,
  children,
}: {
  id?: string;
  title: ReactNode;
  /** The id of the title, for a control or a button the title names or describes. */
  titleId?: string;
  description?: ReactNode;
  /** Where the value comes from, or what state the row is in. */
  status?: ReactNode;
  statusId?: string;
  /** A managed policy locks the row: its status says who set it. */
  managed?: boolean;
  reset?: ReactNode;
  inheritance?: ReactNode;
  /** Shows the inheritance button only while the row is hovered or holds the focus. */
  quietInheritance?: boolean;
  control?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <div
      id={id}
      tabIndex={-1}
      data-slot="settings-row"
      data-has-children={children ? "" : undefined}
      className="settings-row"
    >
      <div className="settings-row-main">
        <div className="settings-row-text">
          <div className="settings-row-head">
            <h3 id={titleId} className="settings-row-title">
              {title}
            </h3>
            {reset && <span className="settings-row-slot">{reset}</span>}
            {inheritance && (
              <span className="settings-row-slot" data-quiet={quietInheritance ? "" : undefined}>
                {inheritance}
              </span>
            )}
          </div>
          {description && <p className="settings-row-description">{description}</p>}
          {(status || managed) && (
            <div id={statusId} className="settings-row-status">
              {status}
              {managed && <ManagedBy />}
            </div>
          )}
        </div>
        {control && <div className="settings-row-control">{control}</div>}
      </div>
      {children && <div className="settings-row-children">{children}</div>}
    </div>
  );
}

/** A control this scope cannot change: it shows its value, takes no input and says why. */
export function SettingsInertControl({
  titleId,
  reason,
  children,
}: {
  titleId: string;
  reason: string;
  children: ReactNode;
}) {
  return (
    <TooltipRoot>
      <TooltipTrigger>
        <span
          tabIndex={0}
          role="group"
          aria-disabled="true"
          aria-labelledby={titleId}
          aria-description={reason}
          className="settings-inert"
        >
          <div inert>{children}</div>
        </span>
      </TooltipTrigger>
      <TooltipContent side="top">{reason}</TooltipContent>
    </TooltipRoot>
  );
}

/** A 20px icon button with its name as a tooltip. */
export function SettingsMicroButton({
  icon,
  label,
  describedBy,
  accent,
  onClick,
  ...rest
}: {
  icon: SettingsIconName;
  label: string;
  describedBy?: string;
  accent?: boolean;
  onClick?: (event: MouseEvent<HTMLButtonElement>) => void;
}) {
  return (
    <TooltipRoot>
      <TooltipTrigger>
        <button
          {...rest}
          type="button"
          aria-label={label}
          aria-describedby={describedBy}
          data-accent={accent ? "" : undefined}
          className="settings-micro"
          onClick={onClick}
        >
          <SettingsIcon name={icon} />
        </button>
      </TooltipTrigger>
      <TooltipContent side="top">{label}</TooltipContent>
    </TooltipRoot>
  );
}

/** The reset beside a row's title. The focus stays on the row, which outlives the button. */
export function SettingResetButton({
  label,
  describedBy,
  onReset,
}: {
  label: string;
  /** The row's title, when `label` does not carry the row's name. */
  describedBy?: string;
  onReset: () => void;
}) {
  return (
    <SettingsMicroButton
      icon="undo-2"
      label={label}
      describedBy={describedBy}
      onClick={(event) => {
        event.stopPropagation();
        event.currentTarget.closest<HTMLElement>('[data-slot="settings-row"]')?.focus({ preventScroll: true });
        onReset();
      }}
    />
  );
}

/** The fold at the foot of a group. A link or a search result for one of `targetIds` opens it. */
export function AdvancedSettings({ targetIds, children }: { targetIds: readonly string[]; children: ReactNode }) {
  const t = useTranslation();
  const hash = useSettingsHash();
  const panel = useId();
  const [open, setOpen] = useState(() => targetIds.includes(hash));
  const [seen, setSeen] = useState(hash);
  if (seen !== hash) {
    setSeen(hash);
    if (hash && targetIds.includes(hash)) setOpen(true);
  }
  return (
    <>
      <button
        type="button"
        aria-expanded={open}
        aria-controls={open ? panel : undefined}
        className="settings-advanced-trigger"
        onClick={() => setOpen((shown) => !shown)}
      >
        <SettingsIcon name="chevron-right" />
        {t("Advanced")}
      </button>
      {open && (
        <div id={panel} className="settings-advanced-panel">
          {children}
        </div>
      )}
    </>
  );
}

/** A tooltip over any one element. */
export function SettingsTooltip({ label, children }: { label: string; children: ReactElement }) {
  return (
    <TooltipRoot>
      <TooltipTrigger>{children}</TooltipTrigger>
      <TooltipContent side="bottom">{label}</TooltipContent>
    </TooltipRoot>
  );
}
