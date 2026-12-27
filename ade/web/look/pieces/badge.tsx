import { Badge } from "@rokartur/ui/badge";

const tones = ["neutral", "success", "info", "warning", "danger"] as const;
const row = { display: "flex", alignItems: "center", gap: 12 };

export default () => (
  <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 12, padding: 24 }}>
    <div style={row}>{tones.map((tone) => <Badge key={tone} size="sm" tone={tone}>{tone}</Badge>)}</div>
    <div style={row}>{tones.map((tone) => <Badge key={tone} tone={tone}>{tone}</Badge>)}</div>
    <div style={row}>{["12", "Set by policy", "3 of 14", "Not installed yet"].map((text) => <Badge key={text} size="sm">{text}</Badge>)}</div>
  </div>
);
