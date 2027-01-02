import { cn } from "cn";
import type { ReactNode } from "react";

/** A titled part of a provider's detail. */
export function Section({
  title,
  description,
  action,
  children,
}: {
  title: string;
  description?: string;
  action?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <section aria-label={title} className="space-y-2">
      <div className="flex min-h-7 items-center gap-2">
        <h4 className="flex-1 text-sm font-medium">{title}</h4>
        {action}
      </div>
      {description && <p className="text-xs text-secondary">{description}</p>}
      {children}
    </section>
  );
}

/** T3's settings group: a rounded card whose rows a hairline divides. */
export function Group({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <div
      className={cn(
        "overflow-hidden rounded-panel border border-border/60 bg-surface *:not-first:border-t *:not-first:border-border/50",
        className,
      )}
    >
      {children}
    </div>
  );
}
