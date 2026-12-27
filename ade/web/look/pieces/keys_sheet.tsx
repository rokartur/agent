import { holds } from "./keys_app";
import { Button } from "@rokartur/ui/button";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import { ShortcutSheet } from "../../src/shortcuts";

holds('{"ade::ToggleSidebar": "ctrl-shift-u", "ade::CommandPalette": null}');
const client = new QueryClient();

export default () => {
  const [open, setOpen] = useState(false);
  return (
    <QueryClientProvider client={client}>
      <div style={{ padding: 24 }}>
        <Button onClick={() => setOpen(true)}>Shortcuts</Button>
        <ShortcutSheet open={open} close={() => setOpen(false)} />
      </div>
    </QueryClientProvider>
  );
};
