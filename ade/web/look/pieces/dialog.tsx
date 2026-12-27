import { Button } from "@rokartur/ui/button";
import { AlertDialog, Dialog, DialogBody, DialogClose, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useState } from "react";

export default () => {
  const [open, setOpen] = useState(false);
  const [alert, setAlert] = useState(false);
  return (
    <div style={{ padding: 24 }}>
      <Button onClick={() => setOpen(true)}>Rename</Button>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogPopup>
          <DialogHeader title="Rename session" description="The name shows in the sidebar and in the window's title." />
          <DialogBody>
            <p style={{ margin: 0 }}>The agent keeps working while you rename it.</p>
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8, marginTop: 16 }}>
              <DialogClose render={<Button variant="ghost" />}>Cancel</DialogClose>
              <Button onClick={() => setAlert(true)}>Delete…</Button>
            </div>
          </DialogBody>
          <AlertDialog open={alert} onOpenChange={setAlert}>
            <DialogPopup className="w-96">
              <DialogHeader title="Delete session?" />
              <DialogBody>This cannot be undone.</DialogBody>
            </DialogPopup>
          </AlertDialog>
        </DialogPopup>
      </Dialog>
    </div>
  );
};
