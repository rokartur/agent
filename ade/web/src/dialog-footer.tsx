import { cn } from "cn";
import type { ComponentProps } from "react";

/** The buttons that end a dialog, on a band along its lower edge. The last child of the dialog's body. */
export function DialogFooter({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      {...props}
      className={cn(
        "-mx-6 -mb-6 mt-4 flex flex-wrap items-center justify-end gap-2 border-t border-border bg-surface-muted/72 px-6 py-4",
        className,
      )}
    />
  );
}
