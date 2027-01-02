import { ContextMenuRow, ContextMenuRoot, useContextMenu } from "@rokartur/ui/context-menu";
import { AnimatePresence, motion } from "motion/react";
import type { ReactNode } from "react";
import { notify } from "./add-project-toasts";
import { ContextTarget } from "./context-target";
import { useTranslation } from "./internationalization";
import { arriving, leaving } from "./motion";

export function BranchMenu({ branch, children }: { branch?: string | null; children: ReactNode }) {
  const t = useTranslation();
  if (!branch) return children;
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(branch);
    } catch {
      notify({ type: "error", title: t("Could not copy the branch name. Check clipboard access and try again.") });
    }
  };
  return (
    <ContextMenuRoot
      label={t("Branch")}
      items={[{ id: "copy-branch", label: t("Copy branch name"), onSelect: () => void copy() }]}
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
  return (
    <AnimatePresence>
      {open && (
        <motion.div
          ref={(node) => {
            if (!node) return;
            menuRef.current = node;
            // Safari before 17 has no popovers and does not know the selector.
            if ("popover" in node && !node.matches(":popover-open")) node.showPopover();
          }}
          role="menu"
          aria-label={label}
          tabIndex={-1}
          popover="manual"
          className="fixed inset-auto m-0 origin-top-left rounded-panel border bg-surface-raised p-1.25 text-foreground shadow-floating"
          style={{ left: point.x, top: point.y }}
          initial={{ opacity: 0, scale: 0.96 }}
          animate={{ opacity: 1, scale: 1, transition: arriving }}
          exit={{ opacity: 0, scale: 0.98, transition: leaving }}
          onKeyDown={actions.onMenuKeyDown}
          onFocus={actions.onMenuFocus}
        >
          {items.map((item, index) => (
            <ContextMenuRow key={item.id} item={item} index={index} />
          ))}
        </motion.div>
      )}
    </AnimatePresence>
  );
}
