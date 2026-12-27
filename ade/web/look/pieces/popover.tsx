import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";

export default () => (
  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-end", padding: 24, height: 432 }}>
    <Popover>
      <PopoverTrigger render={<Button />}>Details</PopoverTrigger>
      <PopoverContent aria-label="Details">
        <p style={{ margin: 0 }}>Its branch is two commits ahead of the one it started from.</p>
        <Button size="sm" style={{ marginTop: 12 }}>Update</Button>
      </PopoverContent>
    </Popover>
    <Popover>
      <PopoverTrigger render={<Button />}>Usage</PopoverTrigger>
      <PopoverContent align="end" className="w-72 p-0" aria-label="Usage"><div style={{ padding: 8 }}>This week</div></PopoverContent>
    </Popover>
  </div>
);
