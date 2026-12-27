import { Checkbox } from "@rokartur/ui/checkbox";
import { useState } from "react";

const row = { display: "flex", alignItems: "center", gap: 12 };

export default () => {
  const [on, setOn] = useState(false);
  return (
    <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 12, padding: 24 }}>
      <div style={row}>
        <Checkbox aria-label="Live" checked={on} onCheckedChange={(next) => setOn(next)} />
        <Checkbox aria-label="Off" checked={false} />
        <Checkbox aria-label="On" checked />
        <Checkbox aria-label="Some" checked={false} indeterminate />
        <Checkbox aria-label="Off, disabled" checked={false} disabled />
        <Checkbox aria-label="On, disabled" checked disabled />
        <Checkbox aria-label="Some, disabled" checked={false} indeterminate disabled />
      </div>
      <Checkbox label="Copy the session's files" checked />
      <Checkbox label="Delete the worktree" description="Its branch stays, with what was committed." checked={false} />
      <Checkbox checked={false}><span className="font-mono">main</span> only</Checkbox>
    </div>
  );
};
