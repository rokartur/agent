import { Button } from "@rokartur/ui/button";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import type { ReactNode } from "react";

const Tip = ({ name, side, className, children }: { name: string; side?: "top" | "bottom" | "left"; className?: string; children: ReactNode }) => (
  <TooltipRoot>
    <TooltipTrigger><Button variant="secondary">{name}</Button></TooltipTrigger>
    <TooltipContent side={side} className={className}>{children}</TooltipContent>
  </TooltipRoot>
);

export default () => (
  <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: 48, padding: 64 }}>
    <Tip name="Short">Open the pull request</Tip>
    <Tip name="Long" side="bottom">The agent writes the title and the body from the commits, and asks before anything is sent</Tip>
    <Tip name="Code" side="bottom" className="max-w-[min(40rem,90vw)] font-mono text-xs break-all">/usr/local/bin</Tip>
    <div style={{ alignSelf: "flex-end" }}>
      <Tip name="Rich" side="left" className="max-w-80 border-border bg-surface-raised px-2 py-1 text-foreground">
        <div className="grid gap-1"><span className="font-medium">Context</span><span className="text-secondary">12,400 of 200,000 tokens</span></div>
      </Tip>
    </div>
  </div>
);
