// The small parts the panel of one pull request is made of.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { MenuTrigger } from "@rokartur/ui/menu";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import { useState, type ComponentProps, type CSSProperties, type ReactElement, type ReactNode } from "react";
import type { IconName } from "../icons";
import { notify } from "./add-project-toasts";
import { relativeTime } from "./diagnostics-model";
import { useEditDraft, usePrivateTo } from "./forge-drafts";
import { forgePicture, type ForgeAction, type ForgeItem, type ForgeOutcome, type ForgeScope } from "./forge-ipc";
import { takingTurns } from "./forge-list-model";
import { can, itemOf, type Outcome } from "./forge-panel-model";
import { Icon } from "./icon";
import { IconSwap } from "./icon-swap";
import type { Translate } from "./internationalization";
import { useTranslation } from "./internationalization";
import { pauseOffscreen } from "./motion";
import "./forge-panel.css";

/** Does `action`; `taken` runs once the host took it, in whole or in part, never when it failed or was not confirmed. */
export type Act = (action: ForgeAction, taken?: (outcome: ForgeOutcome) => void) => Promise<void>;
/** What every part of the panel is told: the item as it shows, and how to change it. */
export type Shown = {
  /** Empty for an item of a project no session works in. */
  session: string;
  /** Where it is read and changed: the session, or the project. */
  scope: ForgeScope;
  number: number;
  /** Its address on the host, which its drafts are kept under. */
  page: string;
  shown: ForgeItem;
  busy: boolean;
  act: Act;
  /** Puts words in the session's composer. */
  handOff?: (text: string) => void;
};

export const ago = (at: number, t: Translate) => relativeTime(Date.now() - at, t).label;

export function copy(text: string, t: Translate) {
  void navigator.clipboard.writeText(text);
  notify({ type: "success", title: t("Copied"), description: text });
}

export function Hint({ text, children }: { text: ReactNode; children: ReactElement }) {
  return (
    <TooltipRoot>
      <TooltipTrigger>{children}</TooltipTrigger>
      <TooltipContent side="bottom">{text}</TooltipContent>
    </TooltipRoot>
  );
}

/** A picture's address on its host, and the scope that may read it. */
export type Picture = { scope: ForgeScope; url: string };
export const pictureOf = ({ scope, shown }: Pick<Shown, "scope" | "shown">, login = ""): Picture => ({
  scope,
  url: shown.pictures?.[login] ?? "",
});
const inTurn = takingTurns(4);

/** Someone's picture in a circle, or the first letter of their login when the host gives none. */
export function Face({
  login,
  size,
  picture,
  className,
  ...props
}: { login: string; size: number; picture?: Picture } & ComponentProps<"span">) {
  const url = picture?.url ?? "";
  const read = useQuery({
    queryKey: ["forge-picture", url],
    queryFn: () => inTurn(() => forgePicture(picture!.scope, url)),
    enabled: !!url,
    staleTime: Infinity,
    // One the host refused stays a letter: every row of a list would ask again.
    retry: false,
    retryOnMount: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  return (
    <span
      aria-hidden
      {...props}
      className={cn(
        "flex flex-none items-center justify-center overflow-hidden rounded-full bg-surface-muted font-medium text-secondary uppercase",
        className,
      )}
      style={{ width: size, height: size, fontSize: size * 0.55, lineHeight: `${size}px` }}
    >
      {read.data ? <img alt="" src={read.data} className="size-full object-cover" /> : login.slice(0, 1)}
    </span>
  );
}

/** A label in its own color, which the host keeps as six hex digits, or in grey. */
export function LabelChip({
  name,
  color = "",
  className,
  children,
  ...props
}: { name: string; color?: string } & ComponentProps<"span">) {
  const digits = color.replace(/^#/, "");
  const own = /^[0-9a-f]{6}$/i.test(digits);
  return (
    <span
      {...props}
      style={own ? ({ "--label": `#${digits}` } as CSSProperties) : undefined}
      className={cn(
        "min-w-0 items-center gap-1 rounded-[0.25rem] px-1 font-medium",
        own
          ? "bg-[color-mix(in_srgb,var(--label)_8%,transparent)] text-[color-mix(in_srgb,var(--label)_30%,var(--foreground))] dark:bg-[color-mix(in_srgb,var(--label)_12%,transparent)] dark:text-[color-mix(in_srgb,var(--label)_45%,var(--foreground))]"
          : "bg-surface-muted text-secondary",
        className,
      )}
    >
      <span className="truncate">{name}</span>
      {children}
    </span>
  );
}

/** The item's title, with a pencil that turns it into a field. */
export function TitleRow({ session, page, shown, busy, act }: Shown) {
  const t = useTranslation();
  const title = itemOf(shown).title ?? "";
  // Kept under the title it had when the rename began: a new one from the host ends it.
  const { draft, begin, change, close } = useEditDraft(page, `title ${title}`, title, usePrivateTo(session));
  // A rename kept from an earlier visit does not take the focus.
  const [begun, setBegun] = useState(false);
  if (draft === undefined)
    return (
      <div className="group mt-1 flex min-h-7 items-center gap-1">
        <h2 className="line-clamp-2 min-w-0 text-base leading-snug font-semibold wrap-anywhere">{title}</h2>
        {can(shown, "edit") && (
          <GlyphButton
            icon="pencil"
            label={t("Edit title")}
            className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100 pointer-coarse:opacity-100"
            onClick={() => {
              begin();
              setBegun(true);
            }}
          />
        )}
      </div>
    );
  return (
    <form
      className="mt-1 flex items-center gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        const next = draft.trim();
        if (next && next !== title) void act({ type: "rename", title: next }, close);
        else close();
      }}
    >
      <div className="min-w-0 flex-1">
        <Input
          autoFocus={begun}
          label={t("Title")}
          hideLabel
          value={draft}
          disabled={busy}
          onChange={(event) => change(event.target.value)}
          onKeyDown={(event) => {
            if (event.key !== "Escape") return;
            event.preventDefault();
            event.stopPropagation();
            close();
          }}
        />
      </div>
      <Button type="submit" size="sm" disabled={busy}>
        {t("Save")}
      </Button>
      <Button type="button" variant="secondary" size="sm" disabled={busy} onClick={close}>
        {t("Cancel")}
      </Button>
    </form>
  );
}

/** Over an edit of a text that the host has changed since. */
export function StaleEdit({ load }: { load: () => void }) {
  const t = useTranslation();
  return (
    <p role="status" className="flex flex-wrap items-center gap-x-2 text-xs text-warning">
      {t("This text changed on the host after you began. Saving replaces the newer one.")}
      <Button variant="ghost" size="sm" onClick={load}>
        {t("Load the newer text")}
      </Button>
    </p>
  );
}

/** The "..." that opens a menu of 24 px. */
export function MoreTrigger() {
  const t = useTranslation();
  return (
    <MenuTrigger
      aria-label={t("More")}
      title={t("More")}
      className="flex size-6 flex-none items-center justify-center rounded-md text-secondary hover:bg-foreground/4 hover:text-foreground aria-expanded:bg-foreground/4"
    >
      <Icon name="ellipsis" className="size-4" />
    </MenuTrigger>
  );
}

/** A 24 px button of a glyph alone. */
export function GlyphButton({
  icon,
  label,
  size = 14,
  className,
  ...props
}: Omit<ComponentProps<typeof Button>, "children" | "variant" | "size"> & {
  icon: IconName;
  label: string;
  size?: 14 | 16;
}) {
  return (
    <Button
      variant="ghost"
      size="icon-xs"
      title={label}
      aria-label={label}
      {...props}
      className={cn("flex-none", className)}
    >
      <Icon name={icon} className={size === 14 ? "size-3.5" : "size-4"} />
    </Button>
  );
}

/** A quiet button of 12 px words beside a heading. */
export function SmallButton({
  icon,
  children,
  className,
  ...props
}: ComponentProps<typeof Button> & { icon: IconName }) {
  return (
    <Button variant="ghost" size="xs" {...props} className={className}>
      <Icon name={icon} className="size-3.5" />
      {children}
    </Button>
  );
}

const OUTCOMES: Record<Outcome, [IconName, string]> = {
  Passed: ["circle-check", "text-success"],
  Skipped: ["circle-check", "text-muted"],
  Failed: ["circle-x", "text-danger"],
  Running: ["loader-circle", "animate-spin text-warning motion-reduce:animate-none"],
};
export function OutcomeIcon({ outcome }: { outcome: Outcome }) {
  const [icon, className] = OUTCOMES[outcome];
  return (
    <IconSwap at={outcome}>
      <Icon
        name={icon}
        ref={outcome === "Running" ? pauseOffscreen : undefined}
        className={cn("size-3.5 flex-none", className)}
      />
    </IconSwap>
  );
}

/** A field of one line with its button, whose text becomes an action; it empties once the host took it. */
export function LineField({
  label,
  initial = "",
  action,
  busy,
  send,
}: {
  label: string;
  initial?: string;
  action: string;
  busy: boolean;
  send: (text: string, taken: () => void) => void | Promise<void>;
}) {
  const [text, setText] = useState(initial);
  const [kept, keep] = useState(initial);
  if (kept !== initial) {
    keep(initial);
    setText(initial);
  }
  return (
    <form
      className="flex min-w-0 flex-1 items-center gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        if (busy || !text.trim()) return;
        const sent = text;
        void send(text.trim(), () => {
          if (!initial) setText((now) => (now === sent ? "" : now));
        });
      }}
    >
      <div className="min-w-30 flex-1">
        <Input
          label={label}
          hideLabel
          placeholder={label}
          value={text}
          onChange={(event) => setText(event.target.value)}
        />
      </div>
      <Button type="submit" variant="secondary" size="sm" disabled={busy || !text.trim()}>
        {action}
      </Button>
    </form>
  );
}

/** A part of the summary under a heading that folds it and stays in view while its content scrolls. */
export function Section({
  title,
  open,
  onOpenChange,
  end,
  children,
}: {
  title: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  end?: ReactNode;
  children: ReactNode;
}) {
  const [shown, show] = useState(open);
  if (open && !shown) show(true);
  return (
    <section aria-label={title} className="forge-section">
      <header>
        <button
          type="button"
          aria-expanded={open}
          className="flex items-center gap-1 rounded-sm hover:text-foreground"
          onClick={() => onOpenChange(!open)}
        >
          {title}
          <Icon name="chevron-right" className={cn("size-3.5 transition-transform", open && "rotate-90")} />
        </button>
        {end}
      </header>
      <div className="forge-fold" inert={!open} data-folded={!open || undefined}>
        <div>{shown && <div className="px-4 pb-4">{children}</div>}</div>
      </div>
    </section>
  );
}

/** A 24 px line of the item's facts: what they are, then the facts. */
export function MetaRow({ icon, label, children }: { icon: IconName; label: string; children: ReactNode }) {
  return (
    <div className="flex min-h-6 items-center gap-2 text-xs text-muted">
      <span className="flex w-24 flex-none items-center gap-1.5">
        <Icon name={icon} className="size-3.5" />
        {label}
      </span>
      <div role="group" aria-label={label} className="flex min-w-0 flex-wrap items-center gap-1.5">
        {children}
      </div>
    </div>
  );
}

/** Names in frames, each with its × where the host lets them go. */
export function Removable({
  label,
  none,
  names,
  busy,
  remove,
}: {
  label: string;
  none: string;
  names: string[];
  busy: boolean;
  remove?: (name: string) => void | Promise<void>;
}) {
  const t = useTranslation();
  return (
    <p className="flex flex-wrap items-center gap-1 text-xs text-secondary">
      {`${t(label)}: ${names.length === 0 ? t(none) : ""}`}
      {names.map((name) => (
        <span key={name} className="flex items-center gap-1 rounded-md border border-border px-1">
          {name}
          {remove && (
            <button
              type="button"
              aria-label={t("Remove {name}", { name })}
              disabled={busy}
              onClick={() => void remove(name)}
            >
              ×
            </button>
          )}
        </span>
      ))}
    </p>
  );
}
