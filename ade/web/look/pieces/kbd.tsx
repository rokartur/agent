import { Kbd } from "@rokartur/ui/kbd";
import { Icon } from "../../src/icon";

const row = { display: "flex", alignItems: "center", gap: 12 };

export default () => (
  <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 12, padding: 24 }}>
    <div style={row}>{["l", "j", "1", "9", "0", "/", "enter", "alt+1", "alt+9", "mod+shift+p"].map((keys) => <Kbd key={keys} keys={keys} size="sm" />)}</div>
    <div style={row}>{["esc", "tab", "backspace", "delete", "space", "up", "down", "left", "right", "pageup", "pagedown", "home", "end"].map((keys) => <Kbd key={keys} keys={keys} size="sm" />)}</div>
    <div style={row}>
      <span className="inline-flex items-center gap-0.5">
        {["⌃", "⇧", "K"].map((part) => <Kbd key={part} size="sm"><span>{part}</span></Kbd>)}
      </span>
      <Kbd size="sm" aria-hidden>/</Kbd>
      <Kbd size="sm"><Icon name="search" className="size-3" /></Kbd>
    </div>
  </div>
);
