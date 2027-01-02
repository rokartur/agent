import { buttonClass } from "@rokartur/ui/button";
import { cn } from "cn";
import type { ComponentProps } from "react";

/** The kit's button in the colors of the slide under it (`slideVars`), at least 44 px high as `touch`. */
export function StoryButton({
  size,
  className,
  ...props
}: ComponentProps<"button"> & { readonly size: "lg" | "touch" }) {
  return (
    <button
      type="button"
      {...props}
      className={cn(
        buttonClass({ variant: "secondary", size: "lg" }),
        size === "touch" && "min-h-11 min-w-11",
        "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-(--hg-chrome)",
        className,
      )}
    />
  );
}
