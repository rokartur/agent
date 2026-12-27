import { Switch } from "@rokartur/ui/switch";
import { useState } from "react";

const row = { display: "flex", alignItems: "center", gap: 24 };

export default () => {
  const [on, setOn] = useState(false);
  return (
    <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 12, padding: 24 }}>
      <div style={row}>
        <Switch aria-label="Live" checked={on} onCheckedChange={(next) => setOn(!!next)} />
        <Switch aria-label="Off" checked={false} />
        <Switch aria-label="On" checked />
        <Switch aria-label="Off, disabled" checked={false} disabled />
        <Switch aria-label="On, disabled" checked disabled />
      </div>
      <Switch label="Client access" checked />
      <Switch label="Network access" checked={false} />
      <Switch label="Set by policy" checked disabled />
    </div>
  );
};
