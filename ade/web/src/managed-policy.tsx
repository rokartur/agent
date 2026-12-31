// Who manages this computer: the organization a managed policy names, with its support page. Every place the policy
// locks says so with ManagedBy. Its refusals from the app already name both, so PanelText makes their address a link.
// Adapted from T3 Code, apps/web/src/components/ManagedPolicy.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useSyncExternalStore } from "react";
import { notify } from "./add-project-toasts";
import { useTranslation } from "./internationalization";
import { managedPolicy, openLink, type ManagedPolicy } from "./ipc";
import { platformContext } from "./keys-context";

/** Read once: the app reads the policy at its start only. */
let policy: ManagedPolicy | null = null;
let asked = false;
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  if (!asked && platformContext().isDesktop) {
    asked = true;
    void managedPolicy().then(
      (answer) => {
        policy = answer;
        for (const each of listeners) each();
      },
      () => (asked = false),
    );
  }
  return () => void listeners.delete(listener);
}
const current = () => policy;

/** The managed policy of this computer, or null without one. */
export const useManagedPolicy = () => useSyncExternalStore(subscribe, current, current);

/** "Managed by <organization>." with a link to its support page. */
export function ManagedByFace({ policy }: { policy: Pick<ManagedPolicy, "owner" | "support_url"> }) {
  const t = useTranslation();
  const url = policy.support_url;
  return (
    <span data-managed-by className="block text-secondary">
      {t("Managed by {organization}.", { organization: policy.owner })}
      {url && (
        <>
          {" "}
          <a
            href={url}
            title={url}
            className="text-foreground underline underline-offset-2"
            onClick={(event) => {
              event.preventDefault();
              void openLink("", url).catch(() => notify({ type: "warning", title: t("Could not open this link.") }));
            }}
          >
            {t("Get help")}
          </a>
        </>
      )}
    </span>
  );
}

export function ManagedBy() {
  const policy = useManagedPolicy();
  return policy && <ManagedByFace policy={policy} />;
}
