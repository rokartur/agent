import { useContextMenu } from "@rokartur/ui/context-menu";
import type { ComponentProps, ReactNode } from "react";

/** A row or tab is itself the menu target. Escape returns focus to that same control. */
export function ContextTarget({ children }: { children: (props: ComponentProps<"div">) => ReactNode }) {
  const { state, actions } = useContextMenu();
  return children({
    ref: state.targetRef,
    "aria-haspopup": "menu",
    "aria-expanded": state.open,
    onContextMenu(event) {
      event.preventDefault();
      actions.showMenu(event.clientX, event.clientY);
    },
    onKeyDownCapture: actions.onTargetKeyDown,
  });
}
