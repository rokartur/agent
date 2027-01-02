import { Button } from "@rokartur/ui/button";
import { cn } from "cn";
import type { ReactNode } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import "./panel.css";

/** What a surface of the panel shows until it is read: the shape of a diff, or a spinner in its middle. */
export function PanelLoading({ label, kind = "spinner" }: { label: string; kind?: "diff" | "spinner" }) {
  if (kind === "diff") return <DiffShape label={label} />;
  return (
    <div role="status" className="flex h-full items-center justify-center">
      <Icon name="loader-circle" className="size-6 animate-spin text-muted motion-reduce:animate-none" />
      <span className="sr-only">{label}</span>
    </div>
  );
}

/** Why a surface has nothing to show. */
export function PanelFailure({ retry, children }: { retry?: () => void; children: ReactNode }) {
  const t = useTranslation();
  return (
    <div
      role="alert"
      className="flex h-full flex-col items-center justify-center gap-3 p-4 text-center text-xs wrap-anywhere text-danger"
    >
      <p>{children}</p>
      {retry && (
        <Button size="sm" variant="secondary" onClick={retry}>
          {t("Try again")}
        </Button>
      )}
    </div>
  );
}

/** After T3 Code's DiffPanelLoadingState (MIT, public/licenses/t3-code-MIT.txt). */
function DiffShape({ label }: { label: string }) {
  return (
    <div role="status" className="h-full overflow-hidden bg-background">
      <div aria-hidden className="animate-skeleton">
        <FileHead width="w-1/2 max-w-64" />
        <div className="flex h-6 items-center gap-2 ps-2 pe-3">
          <span className="h-px flex-1 bg-border/40" />
          <Bar className="h-2.5 w-24" />
          <span className="h-px flex-1 bg-border/40" />
        </div>
        <div className="space-y-2 px-3 py-2">
          {["w-2/3", "w-4/5", "w-3/5"].map((width) => (
            <div key={width} className="flex items-center gap-3">
              <Bar className="h-2.5 w-5" />
              <Bar className={cn("h-2.5", width)} />
            </div>
          ))}
        </div>
        <FileHead width="w-2/5 max-w-52" />
        <FileHead width="w-3/5 max-w-72" />
      </div>
      <span className="sr-only">{label}</span>
    </div>
  );
}

function FileHead({ width }: { width: string }) {
  return (
    <div className="flex h-8 items-center gap-2 ps-2 pe-3">
      <span className="flex size-5 shrink-0 items-center justify-center">
        <Bar className="size-2.5 rounded-sm" />
      </span>
      <Bar className="size-5 rounded-sm" />
      <Bar className={cn("h-3", width)} />
      <span className="ms-auto flex shrink-0 gap-2">
        <Bar className="h-3 w-5" />
        <Bar className="h-3 w-5" />
      </span>
    </div>
  );
}

const Bar = ({ className }: { className: string }) => (
  <span className={cn("block shrink-0 rounded-full bg-muted/15", className)} />
);
