// The Bitbucket Data Center row of Source control → Source control providers: the server's address and the token that
// goes to that address alone. The texts of its fields are T3 Code's
// (packages/source-control-bitbucket-data-center/src/shared/definition.ts).
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Switch } from "@rokartur/ui/switch";
import { useState, type ComponentProps } from "react";
import {
  dataCenter,
  exposesToken,
  hostOf,
  serverAddress,
  withDataCenter,
  type DataCenter,
} from "./forge-data-center-model";
import type { ForgeHostStatus } from "./forge-ipc";
import { ForgeRow, TextRow, type ForgeDraft } from "./forge-settings-parts";
import { useTranslation } from "./internationalization";
import { SettingsTooltip } from "./settings-layout";
import { SwitchRow } from "./settings-rows";

const LABEL = "Bitbucket Data Center";
const ID = "bitbucket-data-center";

/** A line whose value is read only once it is left: half an address names another host. */
function LeftRow({
  value,
  save,
  ...row
}: Pick<ComponentProps<typeof TextRow>, "title" | "description" | "placeholder"> & {
  value: string;
  save: (value: string) => void;
}) {
  const [typed, setTyped] = useState<string>();
  const leave = () => {
    setTyped(undefined);
    if (typed !== undefined && typed !== value) save(typed);
  };
  return <TextRow {...row} value={typed ?? value} onEdit={setTyped} onCommit={leave} />;
}

export function DataCenterRow({ forge, status }: { forge: ForgeDraft; status?: ForgeHostStatus }) {
  const t = useTranslation();
  const { settings, edit, commit, set } = forge;
  const server = dataCenter(settings);
  const hosts = (part: Partial<DataCenter>) => ({ hosts: withDataCenter(settings, { ...server, ...part }) });
  const account = status?.accounts[0];
  const ready = !!account && !account.error && !server.disabled;
  const line = account
    ? account.error || t("Authenticated as {account}", { account: account.login })
    : t(status?.hint ?? "");
  return (
    <ForgeRow
      mark={ID}
      name={LABEL}
      badge={server.disabled ? t("Off") : status && !ready ? t("Not authenticated") : ""}
      ready={ready}
      summary={line}
      control={
        <SettingsTooltip label={t("Offer when adding or publishing a project")}>
          <span className="inline-flex">
            <Switch
              aria-label={t("Offer {label} when adding or publishing a project", { label: LABEL })}
              checked={settings.offered.includes(ID)}
              disabled={!hostOf(server.url)}
              onCheckedChange={(on) =>
                set({
                  offered: on ? [...settings.offered, ID] : settings.offered.filter((offered) => offered !== ID),
                })
              }
            />
          </span>
        </SettingsTooltip>
      }
    >
      <LeftRow
        title={t("Server URL")}
        description={
          <>
            {t("The address you open Bitbucket at, including any path below the host.")}
            {exposesToken(server.url) && (
              <span role="alert" className="block text-warning">
                {t("Plain http sends the access token unencrypted. Use the server's https address if it has one.")}
              </span>
            )}
          </>
        }
        placeholder="https://bitbucket.example.com"
        value={server.url}
        save={(url) => set(hosts({ url: serverAddress(url) }))}
      />
      {hostOf(server.url) && (
        <>
          <TextRow
            title={t("HTTP access token")}
            description={
              <>
                {t(
                  "Create it in Bitbucket under Manage account → HTTP access tokens, with write access to repositories.",
                )}{" "}
                {t("Where the token is kept: a keychain: or op:// reference.")}
              </>
            }
            placeholder="keychain:<service>"
            value={server.token}
            onEdit={(token) => edit(hosts({ token: token.trim() }))}
            onCommit={commit}
            secret={{ clear: () => set(hosts({ token: "" })) }}
          />
          <LeftRow
            title={t("SSH host")}
            description={t("Only when the SSH addresses of its repositories name another host than the server URL.")}
            placeholder="ssh.bitbucket.example.com"
            value={server.ssh}
            save={(ssh) => set(hosts({ ssh: ssh.trim() }))}
          />
          <SwitchRow
            title={t("Use this host")}
            description={t("Off hides pull requests, issues and Git actions for repositories on {host}.", {
              host: hostOf(server.url),
            })}
            checked={!server.disabled}
            onChange={(on) => set(hosts({ disabled: !on }))}
          />
        </>
      )}
    </ForgeRow>
  );
}
