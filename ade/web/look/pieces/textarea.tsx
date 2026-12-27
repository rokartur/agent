import { Textarea } from "@rokartur/ui/textarea";

export default () => (
  <div style={{ display: "grid", gridTemplateColumns: "280px 280px", gap: 16, padding: 24, alignItems: "start" }}>
    <Textarea label="Message" placeholder="What changed and why" />
    <Textarea label="Notes" description="Only you see them." rows={5} defaultValue={"First line\nA longer second line that has to wrap at the end of the field"} />
    <Textarea label="Arguments" error="One argument in a line." defaultValue="--fast" />
    <Textarea label="Off" disabled defaultValue="Not now" />
    <Textarea label="Script" hideLabel rows={3} className="font-mono text-xs" defaultValue={"#!/bin/sh\necho hi"} />
  </div>
);
