import { Button } from "@rokartur/ui/button";
import {
  Menu, MenuCheckboxItem, MenuContent, MenuGroup, MenuItem, MenuLabel, MenuSeparator, MenuShortcut, MenuSub, MenuSubContent, MenuSubTrigger, MenuTrigger,
} from "@rokartur/ui/menu";
import { Icon } from "../../src/icon";

export default () => (
  <div style={{ padding: 24 }}>
    <Menu>
      <MenuTrigger render={<Button />}>More</MenuTrigger>
      <MenuContent>
        <MenuGroup>
          <MenuLabel>Session</MenuLabel>
          <MenuItem><Icon name="pencil" size={16} />Rename<MenuShortcut>⇧⌘R</MenuShortcut></MenuItem>
          <MenuItem disabled><Icon name="copy" size={16} />Copy link</MenuItem>
        </MenuGroup>
        <MenuCheckboxItem value="details" checked>Show details</MenuCheckboxItem>
        <MenuCheckboxItem value="archived" checked={false}>Show archived</MenuCheckboxItem>
        <MenuSub>
          <MenuSubTrigger>Sort by</MenuSubTrigger>
          <MenuSubContent>
            <MenuItem>Last used</MenuItem>
            <MenuItem>Name</MenuItem>
          </MenuSubContent>
        </MenuSub>
        <MenuSeparator />
        <MenuItem variant="danger"><Icon name="delete" size={16} />Delete</MenuItem>
      </MenuContent>
    </Menu>
  </div>
);
