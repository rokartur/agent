// What Usage shows until its first figures: T3 Code's UsageSkeleton, the page's own shape in gray blocks.
import { cn } from "cn";
import { useTranslation } from "./internationalization";
import { fadesToContent } from "./motion";

const Block = ({ className }: { className?: string }) => (
  <div className={cn("rounded-md bg-surface-muted", className)} />
);

export function UsageSkeleton({ label }: { label: string }) {
  const t = useTranslation();
  return (
    <div ref={fadesToContent} role="status" aria-label={label} aria-busy className="flex flex-col gap-6">
      <div className="grid animate-skeleton gap-6 lg:grid-cols-[minmax(0,18rem)_minmax(0,1fr)]">
        <div className="flex flex-col gap-5">
          <div className="flex flex-col gap-1">
            <Block className="h-10 w-36" />
            <Block className="h-4 w-32" />
          </div>
          {[0, 1, 2].map((row) => (
            <div key={row} className="flex flex-col gap-1">
              <div className="flex min-h-5 items-center justify-between gap-4">
                <span className="flex items-center gap-2">
                  <Block className="size-2 rounded-full" />
                  <Block className="size-4 rounded-full" />
                  <Block className="h-3.5 w-20" />
                </span>
                <Block className="h-3.5 w-14" />
              </div>
              <Block className="h-4 w-36" />
            </div>
          ))}
        </div>
        <div className="flex flex-col gap-3">
          <Block className="h-5 w-24" />
          <Block className="ml-16 h-56" />
        </div>
      </div>
      <div className="flex flex-col gap-2">
        <span className="text-sm font-medium">{t("Totals")}</span>
        <div className="grid animate-skeleton grid-cols-2 gap-x-6 gap-y-4 py-1 md:grid-cols-5">
          {[0, 1, 2, 3, 4].map((figure) => (
            <Block key={figure} className="h-10 w-20" />
          ))}
        </div>
      </div>
      <Block className="h-44 animate-skeleton" />
    </div>
  );
}

export function LimitsSkeleton({ label }: { label: string }) {
  return (
    <div
      ref={fadesToContent}
      role="status"
      aria-label={label}
      aria-busy
      className="flex animate-skeleton flex-col gap-3"
    >
      <Block className="h-5 w-24" />
      <Block className="h-24" />
      <Block className="h-24" />
    </div>
  );
}
