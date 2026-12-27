import { Input } from "@rokartur/ui/input";

export default () => (
  <div style={{ display: "grid", gridTemplateColumns: "280px 280px", gap: 16, padding: 24, alignItems: "start" }}>
    <Input label="Name" placeholder="My project" />
    <Input label="Command" description="Runs in the project's folder." defaultValue="bun run dev" />
    <Input label="Address" error="This is not an address." defaultValue="htp:/example" />
    <Input label="Off" disabled defaultValue="Not now" />
    <Input label="Password" type="password" defaultValue="secret word" />
    <Input label="Read only" readOnly defaultValue="agent" />
    <Input label="Small" hideLabel placeholder="Filter" className="min-h-7 text-[13px]" />
    <Input label="Code" hideLabel defaultValue="~/Developer/agent" className="font-mono text-xs" />
  </div>
);
