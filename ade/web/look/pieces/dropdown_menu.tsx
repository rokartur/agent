import { DropdownMenuPanel, DropdownMenuRoot, DropdownMenuTrigger } from "@rokartur/ui/dropdown-menu";
import { Icon } from "../../src/icon";

const items = [
  { label: "Open in browser", icon: <Icon name="globe" size={16} /> },
  { label: "Copy", icon: <Icon name="copy" size={16} />, disabled: true },
  { label: "No icon" },
  { label: "Delete", icon: <Icon name="delete" size={16} />, destructive: true, separatorBefore: true },
];

export default () => (
  <div style={{ display: "flex", justifyContent: "space-between", padding: 24 }}>
    <DropdownMenuRoot><DropdownMenuTrigger label="Recent" /><DropdownMenuPanel items={items} /></DropdownMenuRoot>
    <DropdownMenuRoot><DropdownMenuTrigger label="With icon" icon={<Icon name="folder" size={16} />} /><DropdownMenuPanel items={items} /></DropdownMenuRoot>
  </div>
);
