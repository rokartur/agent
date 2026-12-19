import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { MenuItem, PromptInputAddMenu, usePromptInput } from "@rokartur/ui/prompt-input";
import { useQuery } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";
import { snapshotWindow, snapshotWindows } from "./ipc";

export function ComposerAddMenu({ children }: { children?: ReactNode }) {
  const { addFiles } = usePromptInput();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const windows = useQuery({ queryKey: ["snapshot-windows"], queryFn: snapshotWindows, enabled: open });
  const capture = async (id: number) => {
    setBusy(true);
    setError("");
    try {
      const files = await snapshotWindow(id);
      addFiles(files);
      if (!files.some((file) => file.type === "image/png")) {
        setNotice(
          "Attached the window note only. Check Screen Recording permission in System Settings to include a picture.",
        );
      }
      setOpen(false);
    } catch (failure) {
      setError(String(failure));
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <PromptInputAddMenu>
        {navigator.userAgent.includes("Mac") && (
          <MenuItem
            onSelect={() => {
              setError("");
              setNotice("");
              setOpen(true);
            }}
          >
            Attach a window snapshot
          </MenuItem>
        )}
        {children}
      </PromptInputAddMenu>
      {notice && <span role="status">{notice}</span>}
      <Dialog
        open={open}
        onOpenChange={(next) => {
          if (!busy) setOpen(next);
        }}
      >
        <DialogPopup>
          <DialogHeader
            title="Attach a window snapshot"
            description="Choose a window to attach its picture and accessible text."
          />
          <DialogBody>
            {(error || windows.error) && <p role="alert">{error || String(windows.error)}</p>}
            {windows.isLoading && <p role="status">Loading windows…</p>}
            {windows.data?.length === 0 && <p>No other windows are available.</p>}
            <div className="flex max-h-80 flex-col items-start overflow-y-auto">
              {windows.data?.map(([id, label]) => (
                <Button key={id} disabled={busy} variant="ghost" onClick={() => void capture(id)}>
                  {label}
                </Button>
              ))}
            </div>
          </DialogBody>
        </DialogPopup>
      </Dialog>
    </>
  );
}
