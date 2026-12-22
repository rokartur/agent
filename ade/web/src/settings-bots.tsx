// Settings → Labs → Bots: the panel's switch, the read-only mode of every bot, and the way to the channels and the
// import. The switch only changes what this device shows: the bots, their sessions and pins stay.
import { Button } from "@rokartur/ui/button";
import { Switch } from "@rokartur/ui/switch";
import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { changeBots, useBots } from "./bots-ipc";
import { openBots } from "./bots-events";
import { useTranslation } from "./internationalization";
import { SettingsRow } from "./settings-layout";
import { devicePreferences, useDevicePreferences } from "./settings-store";

export function BotsLabs() {
  const t = useTranslation();
  const on = useDevicePreferences().bots;
  const client = useQueryClient();
  const bots = useBots(on);
  const [error, setError] = useState("");
  return (
    <>
      <SettingsRow
        id="bots"
        title={t("Bots")}
        description={t(
          "Show bots and their teams in the sidebar, with an Inbox, active work and a calendar. Turning it off keeps every bot, session and pin.",
        )}
        control={
          <Switch
            aria-label={t("Bots")}
            checked={on}
            onCheckedChange={(next) => devicePreferences.set({ bots: !!next })}
          />
        }
      />
      {on && (
        <>
          <SettingsRow
            id="bots-read-only"
            title={t("Read-only bots")}
            description={t("Bots start no work and change nothing until you turn this off.")}
            status={error || undefined}
            control={
              <Switch
                aria-label={t("Read-only bots")}
                checked={bots.data?.read_only ?? false}
                disabled={!bots.data}
                onCheckedChange={(next) => {
                  setError("");
                  changeBots(client, { type: "read_only", on: !!next }).catch((failure: unknown) =>
                    setError(String(failure)),
                  );
                }}
              />
            }
          />
          <SettingsRow
            id="bots-sources"
            title={t("Bot channels and import")}
            description={t(
              "Take orders from Slack, Teams, email, a calendar and meetings, add the agents of OpenBot, or bring a bot over from Grok Bot.",
            )}
            control={
              <div className="flex gap-2">
                <Button size="sm" variant="secondary" onClick={() => openBots({ page: "channels" })}>
                  {t("Channels")}
                </Button>
                <Button size="sm" variant="secondary" onClick={() => openBots({ page: "import", id: "" })}>
                  {t("Import")}
                </Button>
              </div>
            }
          />
        </>
      )}
    </>
  );
}
