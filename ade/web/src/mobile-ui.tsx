// Small parts every screen of the paired device uses: the screen's heading with Back, the offline label of saved
// answers, and copying where the clipboard API is missing.
import { Button } from "@rokartur/ui/button";
import { cn } from "cn";
import { useEffect, useState, type ReactNode } from "react";
import { Icon } from "./icon";
import { back, useScreen } from "./mobile-routes";
import { ago } from "./mobile-runtime";

export function ScreenTitle({
  children,
  actions,
  backable,
}: {
  children: ReactNode;
  actions?: ReactNode;
  backable?: boolean;
}) {
  const screen = useScreen();
  return (
    <div className="m-screen-head">
      {backable && (
        <Button variant="ghost" size="icon-sm" className="m-back" aria-label="Back" onClick={() => back(screen)}>
          <Icon name="arrow-left" />
        </Button>
      )}
      <h1 className={cn("m-title", !backable && "m-title-root")}>{children}</h1>
      {actions && <div className="m-screen-actions">{actions}</div>}
    </div>
  );
}

/** A minute clock, for labels that say how long ago something was. */
export function useMinute() {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 60_000);
    return () => clearInterval(timer);
  }, []);
  return now;
}

/** Says that what shows was saved on this device and may be out of date (MOB-04). */
export function StaleNote({ at, what }: { at: number | null; what: string }) {
  const now = useMinute();
  if (at === null) return null;
  return (
    <p className="m-stale" role="status" data-testid="stale">
      <Icon name="clock" />
      <span>
        Offline copy of {what}, saved {ago(at, now)}. It may be out of date.
      </span>
    </p>
  );
}

export async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    // Without a secure context the clipboard API is missing: a hidden field still copies.
    const field = document.createElement("textarea");
    field.value = text;
    field.setAttribute("readonly", "");
    field.style.position = "fixed";
    field.style.opacity = "0";
    document.body.append(field);
    field.select();
    const copied = document.execCommand("copy");
    field.remove();
    return copied;
  }
}

export function formatBytes(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}
