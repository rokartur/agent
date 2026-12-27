import { ContextMenuPanel, ContextMenuRoot, ContextMenuTrigger } from "@rokartur/ui/context-menu";
import { Icon } from "../../src/icon";

const items = [
  { id: "open", label: "Open", icon: <Icon name="folder-open" size={16} /> },
  { id: "pin", label: "Pinned", checked: true },
  { id: "plain", label: "Without an icon" },
  { id: "off", label: "Off", disabled: true, icon: <Icon name="copy" size={16} /> },
  { id: "delete", label: "Delete", destructive: true, icon: <Icon name="delete" size={16} /> },
];

export default () => (
  <ContextMenuRoot items={items} label="File">
    <ContextMenuTrigger style={{ margin: 24, width: 200, height: 40, background: "var(--surface-muted)" }}>File</ContextMenuTrigger>
    <ContextMenuPanel />
  </ContextMenuRoot>
);
