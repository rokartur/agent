import { ToastStackAction, ToastStackClose, ToastStackIcon, ToastStackProvider, ToastStackText, ToastStackViewport, useToastStack } from "@rokartur/ui/toast-stack";
import { useEffect } from "react";

function Toasts() {
  const { toast } = useToastStack();
  useEffect(() => {
    toast({ id: "clone", type: "loading", title: "Cloning agent", description: "Receiving objects: 42 %", action: { label: "Cancel", onClick: () => {} } });
    toast({ id: "failed", type: "error", title: "Failed to clone gpui", description: "The host closed the connection before it sent everything that was asked for.", action: { label: "Retry", onClick: () => {} } });
    toast({ id: "low", type: "warning", title: "Low disk space", duration: Infinity });
    toast({ id: "done", type: "success", title: "Cloned kit", description: "~/Developer/kit", duration: Infinity });
  }, [toast]);
  return null;
}

export default () => (
  <ToastStackProvider limit={5}>
    <div style={{ height: 480 }}><Toasts /></div>
    <ToastStackViewport><ToastStackIcon /><ToastStackText /><ToastStackAction /><ToastStackClose /></ToastStackViewport>
  </ToastStackProvider>
);
