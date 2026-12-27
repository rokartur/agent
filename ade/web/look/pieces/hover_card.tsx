import { Button } from "@rokartur/ui/button";
import { HoverCardContent, HoverCardRoot, HoverCardTrigger } from "@rokartur/ui/hover-card";

const One = ({ name, side }: { name: string; side?: "right" }) => (
  <HoverCardRoot openDelay={350}>
    <HoverCardTrigger>
      <Button>{name}</Button>
    </HoverCardTrigger>
    <HoverCardContent side={side}>
      <div className="text-sm font-medium">About {name}</div>
      <div className="text-xs">The agent waits for an answer since this morning, in a worktree of its own.</div>
    </HoverCardContent>
  </HoverCardRoot>
);

export default () => (
  <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 16, padding: 24, minHeight: 200 }}>
    <One name="Beside" side="right" />
    <One name="Session" />
  </div>
);
