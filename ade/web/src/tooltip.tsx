import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { cn } from "cn";
import type { ComponentProps, ReactElement, ReactNode } from "react";
import { labelParts, parse, useKeys, type CommandId } from "./keys";

type Props = {
  label: ReactNode;
  /** The command the control runs: its key in the user's keymap follows the label. */
  command?: CommandId;
  /** A key no command has, as keybindings.json writes it: "secondary-shift-d". */
  keys?: string;
  side?: ComponentProps<typeof TooltipContent>["side"];
  className?: string;
  /** Off while the control shows a menu of its own. */
  off?: boolean;
  /** The control. */
  children: ReactElement;
};

/** Names a control under the pointer and on focus, with the key that does the same. */
export function Tip({ label, command, keys, side, className, off = false, children }: Props) {
  const bound = useKeys();
  const stroke = command ? bound.get(command) : keys ? parse(keys) : null;
  return (
    <TooltipRoot>
      <TooltipTrigger>{children}</TooltipTrigger>
      {!off && (
        // A click goes through it to the button it covers.
        <TooltipContent side={side} className={cn("pointer-events-none", className)}>
          {label}
          {stroke && <Keys parts={labelParts(stroke)} />}
        </TooltipContent>
      )}
    </TooltipRoot>
  );
}

function Keys({ parts }: { parts: string[] }) {
  return (
    <span className="ms-1.5 inline-flex gap-px text-[color-mix(in_oklab,var(--background)_58%,var(--foreground))]">
      {parts.map((part) => (
        <kbd key={part} className="min-w-[1.05em] text-center font-sans">
          {part}
        </kbd>
      ))}
    </span>
  );
}
