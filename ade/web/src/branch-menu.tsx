import { ContextMenuRow, ContextMenuRoot, useContextMenu } from "@rokartur/ui/context-menu";
import { RowLight } from "@rokartur/ui/row-light";
import type { ReactNode } from "react";
import { notify } from "./add-project-toasts";
import { ContextTarget } from "./context-target";
import { useTranslation } from "./internationalization";

export function BranchMenu({ branch, children }: { branch?: string | null; children: ReactNode }) {
  const t = useTranslation();
  if (!branch) return children;
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(branch);
    } catch {
      notify({ type: "error", title: "Could not copy the branch name. Check clipboard access and try again." });
    }
  };
  return (
    <ContextMenuRoot
      label={t("Branch")}
      items={[{ id: "copy-branch", label: "Copy branch name", onSelect: () => void copy() }]}
    >
      <ContextTarget>
        {(target) => (
          <div {...target} className="flex min-w-0" tabIndex={-1}>
            {children}
          </div>
        )}
      </ContextTarget>
      <BranchMenuPanel />
    </ContextMenuRoot>
  );
}

// The workspace dialog lives in the browser's top layer. A portal in document.body
// sits behind it, so keep the menu inside the dialog and raise it as a popover.
function BranchMenuPanel() {
  const { state, actions } = useContextMenu();
  const { open, label, point, menuRef, items } = state;
  if (!open) return null;
  return (
    <div
      ref={(node) => {
        menuRef.current = node;
        // Safari before 17 has no popovers and does not know the selector.
        if (node && "popover" in node && !node.matches(":popover-open")) node.showPopover();
      }}
      role="menu"
      aria-label={label}
      tabIndex={-1}
      popover="manual"
      className="fixed inset-auto m-0 panel [--focus-outline-width:0px]"
      style={{ left: point.x, top: point.y }}
      onKeyDown={actions.onMenuKeyDown}
      onFocus={actions.onMenuFocus}
    >
      <RowLight />
      {items.map((item, index) => (
        <ContextMenuRow key={item.id} item={item} index={index} />
      ))}
    </div>
  );
}
