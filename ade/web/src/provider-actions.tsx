import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { useModelPreferences } from "./model-preferences";
import { providerModelsKey } from "./provider-models-ipc";
import type { ProviderChange, ProviderEntry } from "./providers";
import { VIEWS_KEY } from "./sidebar-prefs";
import { ConfirmDialog } from "./tool-settings-layout";

/** The menu beside a provider's name: a built-in one goes back to its defaults, one added by hand is removed. */
export function ProviderActions({
  entry,
  locked,
  onChange,
}: {
  entry: ProviderEntry;
  locked: boolean;
  onChange: (change: ProviderChange) => Promise<boolean>;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const { save } = useModelPreferences(entry.name, false);
  const [asking, setAsking] = useState(false);
  const { id, name, custom } = entry;
  const reset = async () => {
    if (!(await onChange({ type: "reset", id }))) return;
    save.mutate({ hidden: [], order: [] });
    void client.invalidateQueries({ queryKey: VIEWS_KEY });
    // Reset rather than invalidated, so the open forms start again from what is saved now.
    for (const queryKey of [["provider-launch-options", id], ["provider-profile", id], providerModelsKey(id)])
      void client.resetQueries({ queryKey });
  };
  const confirm = async () => {
    if (custom) await onChange({ type: "remove_custom", name: id.slice("custom:".length) });
    else await reset();
    // A refusal is told on the page, under the dialog.
    return true;
  };
  return (
    <>
      <Menu>
        <MenuTrigger
          disabled={locked}
          aria-label={t("More actions for {name}", { name })}
          className="grid size-7 place-items-center rounded-md text-secondary hover:bg-surface-muted hover:text-foreground"
        >
          <Icon name="ellipsis" className="size-4" />
        </MenuTrigger>
        <MenuContent align="end">
          <MenuItem variant="danger" onClick={() => setAsking(true)}>
            {custom ? t("Remove provider") : t("Reset to defaults")}
          </MenuItem>
        </MenuContent>
      </Menu>
      {asking && (
        <ConfirmDialog
          title={
            custom
              ? t("Remove the {provider} provider?", { provider: name })
              : t("Reset the {provider} provider to its defaults?", { provider: name })
          }
          description={
            custom
              ? t(
                  "Its saved settings, including any custom command, will be removed. Threads that ran it keep their history.",
                )
              : t("Its saved settings, including any custom command, will be removed. Its accounts and sign-ins stay.")
          }
          confirmLabel={custom ? t("Remove provider") : t("Reset to defaults")}
          danger
          onConfirm={confirm}
          onClose={() => setAsking(false)}
        />
      )}
    </>
  );
}
