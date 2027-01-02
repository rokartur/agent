// T3 Code's WorkspaceBreadcrumb.tsx (MIT): where a page's header says what it shows.
import { cn } from "cn";
import { Fragment, type ReactNode } from "react";

export function WorkspaceBreadcrumb({ label, items }: { label: string; items: readonly ReactNode[] }) {
  return (
    <nav aria-label={label} className="min-w-0">
      <ol className="m-0 flex min-w-0 list-none items-center gap-2 p-0 text-sm sm:gap-3">
        {items.map((item, index) => {
          const current = index === items.length - 1;
          return (
            <Fragment key={index}>
              {index > 0 && (
                <li aria-hidden className="shrink-0 text-muted">
                  /
                </li>
              )}
              <li
                aria-current={current ? "page" : undefined}
                className={cn("flex min-w-0 items-center font-medium", !current && "shrink-0 text-muted")}
              >
                {item}
              </li>
            </Fragment>
          );
        })}
      </ol>
    </nav>
  );
}
