import { Button } from "@rokartur/ui/button";
import { useState } from "react";
import { Icon } from "../../src/icon";

const variants = ["primary", "secondary", "ghost", "danger"] as const;
const row = { display: "flex", alignItems: "center", gap: 12 };

/** What changes when it is pressed. */
const Changing = () => {
  const [saved, save] = useState(false);
  const [busy, wait] = useState(false);
  return (
    <div style={row}>
      <Button onClick={() => save(!saved)}>{saved ? "Remembered" : "Save"}</Button>
      <Button variant="secondary" loading={busy} onClick={() => wait(!busy)}>Refresh</Button>
      <Button variant="secondary" onClick={() => wait(!busy)}>Turn</Button>
    </div>
  );
};

export default () => (
  <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 12, padding: 24 }}>
    <div style={row}>{variants.map((variant) => <Button key={variant} size="sm" variant={variant}>{variant}</Button>)}</div>
    <div style={row}>{variants.map((variant) => <Button key={variant} variant={variant}>{variant}</Button>)}</div>
    <div style={row}>{variants.map((variant) => <Button key={variant} disabled variant={variant}>{variant}</Button>)}</div>
    <div style={row}>
      {variants.map((variant) => (
        <Button key={variant} variant={variant}><Icon name="plus" size={16} />{variant}</Button>
      ))}
    </div>
    <Changing />
    <Button variant="ghost" aria-label="Settings" style={{ width: 32, height: 32, padding: 0, borderRadius: 8 }}><Icon name="settings" size={16} /></Button>
  </div>
);
