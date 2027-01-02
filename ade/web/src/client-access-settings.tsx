// Settings → Sharing & access: every client that can connect, and this computer's server: the switch, the networks
// and addresses devices use, the MCP URL, the preview tunnel and terminal access
// (`plans/ade-t3-evidence/client-access.md`). A device pairs with a one-time code shown as a link, a QR code and the
// code itself. A change that ends live connections is asked about first. A pairing's code lives in this component's
// state while its dialog is open, and nowhere else in the page.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Switch } from "@rokartur/ui/switch";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import {
  CLIENT_ACCESS_QUERY,
  clientAccessAddAddress,
  clientAccessCancelPairing,
  clientAccessEnable,
  clientAccessPair,
  clientAccessPairTerminal,
  clientAccessSetTerminals,
  clientAccessRemoveAddress,
  clientAccessRename,
  clientAccessRevokeAll,
  clientAccessSetNetworks,
  clientAccessSetPort,
  clientAccessTicket,
  useClientAccess,
  type ClientAccessView,
  type ClientView,
  type NetworkAddressView,
  type PairingTicket,
  type Scope,
} from "./client-access-ipc";
import {
  networkNote,
  networkOffNote,
  parsePort,
  portNote,
  presetScopes,
  removeAddressNote,
  suggestedNetworks,
  switchNote,
  toggleScope,
} from "./client-access-model";
import {
  AccessRow,
  AddressesRow,
  ClientDetails,
  ClientsTable,
  Confirm,
  NetworkChoice,
  NetworkRow,
  PairingDetails,
  PairingForm,
  PortRow,
  Ticket,
} from "./client-access-views";
import { deviceRows, hiddenNotes, revocationOf, type Revocation } from "./device-access";
import { AccessPlaces, RevokeDeviceDialog, useAccessComputers } from "./device-access-views";
import { environmentTailscaleHttps, environmentsView } from "./environment-ipc";
import { RowMenu } from "./environment-row";
import { McpRows, UseInAnotherAppButton } from "./external-mcp-settings";
import { Icon } from "./icon";
import { useTranslation, type Translate } from "./internationalization";
import { PairedTerminals } from "./paired-terminals";
import { KeyRow } from "./settings-fields";
import { SettingsGroup, SettingsLoading, SettingsRow, SettingsSection } from "./settings-layout";

/** A change the owner is asked about before it is made. */
type Asked =
  | { kind: "terminals"; enabled: boolean }
  | { kind: "on" }
  | { kind: "off" }
  /** The addresses the question offers and the networks chosen among them; only those are let in. */
  | { kind: "network"; offered: NetworkAddressView[]; chosen: string[] }
  | { kind: "network-off" }
  | { kind: "port"; port: number }
  | { kind: "remove"; origin: string }
  | { kind: "revoke-all" };

type Pairing =
  | {
      step: "form";
      terminal: boolean;
      confirmed: boolean;
      label: string;
      scopes: Scope[];
      address: string;
      error: string;
    }
  | { step: "ticket"; ticket: PairingTicket };

function asked(
  view: ClientAccessView,
  change: Asked,
  t: Translate,
): { title: string; note: string; action: string; danger: boolean } {
  switch (change.kind) {
    case "terminals":
      return change.enabled
        ? {
            title: t("Allow terminal pairing?"),
            note: t(
              "Devices with a dedicated terminal link can read threads and run shell commands as your user. Existing devices keep their current permissions.",
            ),
            action: t("Allow terminal pairing"),
            danger: true,
          }
        : {
            title: t("Turn off terminal access?"),
            note: t(
              "Terminal links and terminal grants will stop working. Pair those devices again to restore access.",
            ),
            action: t("Turn off"),
            danger: true,
          };
    case "on":
      return {
        title: t("Turn on client access?"),
        note: switchNote(view, true, t),
        action: t("Turn on"),
        danger: false,
      };
    case "off":
      return {
        title: t("Turn off client access?"),
        note: switchNote(view, false, t),
        action: t("Turn off"),
        danger: true,
      };
    case "network":
      return {
        title: view.network.enabled ? t("Allow this network?") : t("Turn on network access?"),
        note: networkNote(
          view,
          change.offered.filter((address) => change.chosen.includes(address.network)),
          t,
        ),
        action: view.network.enabled ? t("Allow this network") : t("Turn on"),
        danger: true,
      };
    case "network-off":
      return {
        title: t("Turn off network access?"),
        note: networkOffNote(view, t),
        action: t("Turn off"),
        danger: true,
      };
    case "port":
      return {
        title: t("Change the port?"),
        note: portNote(view, change.port, t),
        action: t("Restart on the new port"),
        danger: true,
      };
    case "remove":
      return {
        title: t("Remove this address?"),
        note: removeAddressNote(view, change.origin, t),
        action: t("Remove"),
        danger: true,
      };
    case "revoke-all":
      return {
        title: t("Sign out all other clients?"),
        note: t(
          "Every paired device stops working with this, what they have open ends, and every waiting pairing link is cancelled. Each device has to be paired again.",
        ),
        action: t("Sign out all other clients"),
        danger: true,
      };
  }
}

export type PairReview = { label: string; scopes: Scope[]; address: string };
export function ClientAccessSettings({ review, close }: { review?: PairReview; close?: () => void } = {}) {
  const t = useTranslation();
  const client = useQueryClient();
  const state = useClientAccess();
  // Under its own key: the Environments page's holds what Tailscale answered, this reads two local files.
  const computer = useQuery({
    queryKey: ["environment-name"],
    queryFn: async () => (await environmentsView()).local.name,
    enabled: !review,
  }).data;
  const here = computer || t("This computer");
  const computers = useAccessComputers(review ? undefined : state.data, here);
  const rows = deviceRows(computers, t);
  const [revoking, setRevoking] = useState<Revocation | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [portText, setPortText] = useState("");
  const [portError, setPortError] = useState("");
  const [addressText, setAddressText] = useState("");
  const [change, setChange] = useState<Asked | null>(null);
  const [changeError, setChangeError] = useState("");
  /** The client, device row or waiting pairing link whose details are open, by its id or key. */
  const [opened, setOpened] = useState<{ id: string; name: string; error: string } | null>(null);
  const [pairing, setPairing] = useState<Pairing | null>(() =>
    review
      ? {
          step: "form",
          label: review.label,
          scopes: review.scopes,
          address: review.address,
          terminal: false,
          confirmed: false,
          error: "",
        }
      : null,
  );
  const closePairing = () => {
    setPairing(null);
    close?.();
  };
  const [copied, setCopied] = useState<"link" | "code" | null>(null);
  const view = state.data;

  /** Runs a command that answers with the new view. Its error goes where `fail` puts it. */
  const run = async (work: () => Promise<ClientAccessView>, fail: (message: string) => void = setError) => {
    setBusy(true);
    try {
      client.setQueryData(CLIENT_ACCESS_QUERY, await work());
      fail("");
      return true;
    } catch (failure) {
      fail(String(failure));
      // The view may have changed all the same: a listener that could not start says why in it.
      void client.invalidateQueries({ queryKey: CLIENT_ACCESS_QUERY });
      return false;
    } finally {
      setBusy(false);
    }
  };
  const suggestAddress = async () => {
    setBusy(true);
    try {
      setAddressText(await environmentTailscaleHttps());
      setError("");
    } catch (failure) {
      setError(String(failure));
    } finally {
      setBusy(false);
    }
  };
  const copy = async (text: string, what: "link" | "code" | null = null) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(what);
      setError("");
    } catch {
      setError(t("Could not copy. Select the text and copy it yourself."));
    }
  };

  if (!view) {
    if (review)
      return (
        <Dialog open onOpenChange={(shown) => !shown && closePairing()}>
          <DialogPopup>
            <DialogHeader title={t("Review pairing request")} />
            <DialogBody>
              {state.isPending ? t("Reading client access…") : String(state.error)}
              <Button variant="secondary" onClick={closePairing}>
                {t("Cancel")}
              </Button>
            </DialogBody>
          </DialogPopup>
        </Dialog>
      );
    return state.isPending ? (
      <SettingsLoading />
    ) : (
      <p role="alert" className="settings-alert">
        {String(state.error)}
      </p>
    );
  }

  const ask = (next: Asked) => {
    setChangeError("");
    setChange(next);
  };
  const confirm = async (asking: Asked) => {
    const done = await run(() => {
      switch (asking.kind) {
        case "terminals":
          return clientAccessSetTerminals(asking.enabled, true);
        case "on":
          return clientAccessEnable(true);
        case "off":
          return clientAccessEnable(false);
        case "network":
          return clientAccessSetNetworks(asking.chosen);
        case "network-off":
          return clientAccessSetNetworks([]);
        case "port":
          return clientAccessSetPort(asking.port);
        case "remove":
          return clientAccessRemoveAddress(asking.origin);
        case "revoke-all":
          return clientAccessRevokeAll();
      }
    }, setChangeError);
    if (done) {
      setChange(null);
      if (asking.kind === "port") setPortText("");
    }
  };
  const submitPort = () => {
    const parsed = parsePort(portText, t);
    if ("error" in parsed) return setPortError(parsed.error);
    setPortError("");
    if (parsed.port === view.port) return setPortText("");
    // Nothing is connected to a server that does not run: the port is set without asking.
    if (!view.running) return void run(() => clientAccessSetPort(parsed.port)).then((done) => done && setPortText(""));
    ask({ kind: "port", port: parsed.port });
  };
  const openPairing = (terminal = false) => {
    setCopied(null);
    setPairing({
      step: "form",
      terminal,
      confirmed: false,
      label: "",
      scopes: terminal ? ["orchestration:read", "terminal:operate"] : presetScopes(view.scopes, "standard"),
      address: "",
      error: "",
    });
  };
  const createLink = async (form: Extract<Pairing, { step: "form" }>) => {
    setBusy(true);
    try {
      const ticket = form.terminal
        ? await clientAccessPairTerminal(form.label.trim(), form.address || null, form.confirmed)
        : await clientAccessPair(form.label.trim(), form.scopes, form.address || null);
      setPairing({ step: "ticket", ticket });
      void client.invalidateQueries({ queryKey: CLIENT_ACCESS_QUERY });
    } catch (failure) {
      setPairing({ ...form, error: String(failure) });
    } finally {
      setBusy(false);
    }
  };
  /** Shows what went wrong with the open client or link in its own dialog. */
  const openedError = (message: string) => setOpened((now) => now && { ...now, error: message });
  const showLink = async (id: string) => {
    setBusy(true);
    try {
      setCopied(null);
      setPairing({ step: "ticket", ticket: await clientAccessTicket(id) });
      setOpened(null);
    } catch (failure) {
      openedError(String(failure));
      void client.invalidateQueries({ queryKey: CLIENT_ACCESS_QUERY });
    } finally {
      setBusy(false);
    }
  };
  const end = (work: () => Promise<ClientAccessView>) =>
    void run(work, openedError).then((done) => done && setOpened(null));
  const question = change && asked(view, change, t);
  const openClient = view.clients.find((paired) => paired.id === opened?.id);
  const openLink = view.pairings.find((waiting) => waiting.id === opened?.id);
  const openRow = openClient ? undefined : rows.find((row) => row.key === opened?.id);
  const revoke = (revocation: Revocation) => {
    setOpened(null);
    setRevoking(revocation);
  };
  const revokeClient = (paired: ClientView) => {
    const row = rows.find(({ places }) => places[0]!.devices.some(({ id }) => id === paired.id))!;
    const alone = row.places.length === 1 && row.places[0]!.devices.length === 1;
    revoke(
      alone
        ? revocationOf(row, computers, t)
        : { name: row.name, targets: [{ computer: computers[0]!, devices: [paired] }], unreached: [] },
    );
  };

  const pairingDialog = pairing && (
    <Dialog open onOpenChange={(shown) => !shown && !busy && closePairing()}>
      <DialogPopup>
        <DialogHeader
          title={
            pairing.step === "form"
              ? pairing.terminal
                ? t("Create terminal link")
                : review
                  ? t("Review pairing request")
                  : t("Create pairing link")
              : t("Pair a device")
          }
          description={
            pairing.step === "form"
              ? t(
                  "Generate a one-time link that another device can use to pair with this computer as an authorized client.",
                )
              : undefined
          }
        />
        <DialogBody>
          {pairing.step === "form" ? (
            <PairingForm
              view={view}
              label={pairing.label}
              scopes={pairing.scopes}
              requested={!!review}
              terminal={pairing.terminal}
              confirmed={pairing.confirmed}
              onConfirm={(confirmed) => setPairing({ ...pairing, confirmed })}
              address={pairing.address}
              busy={busy}
              error={pairing.error}
              onLabel={(label) => setPairing({ ...pairing, label })}
              onScope={(scope, checked) =>
                setPairing({
                  ...pairing,
                  confirmed: false,
                  scopes: toggleScope(pairing.scopes, scope, checked, view.scopes),
                })
              }
              onPreset={(preset) =>
                setPairing({ ...pairing, confirmed: false, scopes: presetScopes(view.scopes, preset) })
              }
              onAddress={(address) => setPairing({ ...pairing, address, confirmed: false })}
              onSubmit={() => void createLink(pairing)}
              onCancel={() => closePairing()}
            />
          ) : (
            <Ticket
              ticket={pairing.ticket}
              view={view}
              copied={copied}
              onCopy={(what, text) => void copy(text, what)}
              onDone={() => closePairing()}
            />
          )}
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
  if (review) return pairingDialog;
  return (
    <>
      <SettingsSection
        id="authorized-clients"
        title={t("Clients")}
        description={t("Every device and browser that can connect, and when each environment last saw it.")}
        headerAction={
          <div className="flex flex-wrap items-center justify-end gap-2">
            <UseInAnotherAppButton />
            {view.clients.length + view.pairings.length > 0 && (
              <RowMenu
                label={t("More actions for clients")}
                actions={[
                  {
                    label: t("Sign out all other clients"),
                    run: () => ask({ kind: "revoke-all" }),
                    disabled: busy || view.locked,
                    danger: true,
                  },
                ]}
              />
            )}
            <Button
              size="sm"
              variant="primary"
              className="pointer-fine:min-h-6! px-2 text-xs"
              disabled={busy || view.locked || !view.running}
              title={view.running ? undefined : t("Turn client access on to pair a device.")}
              onClick={() => openPairing()}
            >
              <Icon name="plus" className="size-3" />
              {t("Create link")}
            </Button>
          </div>
        }
      >
        {error && (
          <p role="alert" className="settings-alert">
            {error}
          </p>
        )}
        <SettingsGroup>
          <ClientsTable
            view={view}
            computers={computers}
            rows={rows}
            onDevice={(row) => {
              const [place] = row.places;
              const own = row.places.length === 1 && place!.computer.link === null && place!.devices.length === 1;
              setOpened({ id: own ? place!.devices[0]!.id : row.key, name: row.name, error: "" });
            }}
            onPairing={(waiting) => setOpened({ id: waiting.id, name: waiting.label || t("Pairing link"), error: "" })}
          />
        </SettingsGroup>
        {hiddenNotes(computers, t).map((note) => (
          <p key={note} className="settings-note">
            {note}
          </p>
        ))}
        {view.clients.length > 0 && (
          <p className="settings-note">
            {t("A device unused for {days} days has to pair again.", { days: view.idle_days })}
          </p>
        )}
      </SettingsSection>

      <SettingsSection
        id="connections-environment"
        title={
          <>
            <Icon name="monitor" className="size-4" />
            {here}
          </>
        }
      >
        <SettingsGroup>
          <AccessRow view={view} busy={busy} onToggle={(enabled) => ask({ kind: enabled ? "on" : "off" })} />
          <NetworkRow
            view={view}
            busy={busy}
            onToggle={(enabled) => {
              const offered = view.network.addresses;
              ask(enabled ? { kind: "network", offered, chosen: suggestedNetworks(offered) } : { kind: "network-off" });
            }}
            onAllow={(address) => ask({ kind: "network", offered: [address], chosen: [address.network] })}
            onCopy={(text) => void copy(text)}
          />
          <AddressesRow
            view={view}
            text={addressText}
            busy={busy}
            onText={setAddressText}
            onSuggest={() => void suggestAddress()}
            onAdd={() => void run(() => clientAccessAddAddress(addressText)).then((done) => done && setAddressText(""))}
            onRemove={(origin) => ask({ kind: "remove", origin })}
            onCopy={(text) => void copy(text)}
          />
          <PortRow
            view={view}
            text={portText}
            error={portError}
            busy={busy}
            onText={(text) => {
              setPortText(text);
              setPortError("");
            }}
            onSubmit={submitPort}
          />
          <SettingsRow
            id="terminal-access"
            title={t("Terminal access")}
            description={t(
              "Only devices paired with a terminal link can run commands. Use HTTPS or a local connection.",
            )}
            control={
              <>
                {view.terminals && (
                  <Button
                    size="sm"
                    variant="secondary"
                    disabled={busy || view.locked || !view.running}
                    onClick={() => openPairing(true)}
                  >
                    {t("Create terminal link")}
                  </Button>
                )}
                <Switch
                  aria-label={t("Terminal access")}
                  checked={view.terminals}
                  disabled={busy || view.locked || (!view.running && !view.terminals)}
                  onCheckedChange={(enabled) => ask({ kind: "terminals", enabled })}
                />
              </>
            }
          >
            {view.terminals && <PairedTerminals />}
          </SettingsRow>
          <KeyRow path="enablePreviewTunnel" />
          <McpRows />
        </SettingsGroup>
      </SettingsSection>

      {change && question && (
        <Dialog open onOpenChange={(shown) => !shown && !busy && setChange(null)}>
          <DialogPopup>
            <DialogHeader title={question.title} />
            <DialogBody>
              <Confirm
                note={question.note}
                action={busy ? t("Working…") : question.action}
                danger={question.danger}
                busy={busy}
                error={changeError}
                ready={change.kind !== "network" || change.chosen.length > 0}
                onConfirm={() => void confirm(change)}
                onCancel={() => setChange(null)}
              >
                {change.kind === "network" && change.offered.length > 1 && (
                  <NetworkChoice
                    addresses={change.offered}
                    chosen={change.chosen}
                    busy={busy}
                    onChoose={(network, checked) =>
                      setChange({
                        ...change,
                        chosen: checked
                          ? [...change.chosen, network]
                          : change.chosen.filter((name) => name !== network),
                      })
                    }
                  />
                )}
              </Confirm>
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
      {opened && (
        <Dialog open onOpenChange={(shown) => !shown && !busy && setOpened(null)}>
          <DialogPopup className="w-[30rem] max-w-[94vw]">
            <DialogHeader
              title={opened.name}
              description={openLink ? t("Pairing link") : openRow ? openRow.device : here}
            />
            <DialogBody>
              {openClient ? (
                <ClientDetails
                  client={openClient}
                  view={view}
                  busy={busy}
                  error={opened.error}
                  onRename={(name) =>
                    void run(() => clientAccessRename(openClient.id, name), openedError).then(
                      (done) => done && setOpened(null),
                    )
                  }
                  onRevoke={() => revokeClient(openClient)}
                />
              ) : openRow ? (
                <AccessPlaces
                  row={openRow}
                  onOpen={(device) => setOpened({ ...opened, id: device.id })}
                  onRevoke={(place, device) =>
                    revoke({ name: openRow.name, targets: [{ computer: place, devices: [device] }], unreached: [] })
                  }
                  onRevokeAll={() => revoke(revocationOf(openRow, computers, t))}
                />
              ) : openLink ? (
                <PairingDetails
                  pairing={openLink}
                  view={view}
                  busy={busy}
                  error={opened.error}
                  onShow={() => void showLink(openLink.id)}
                  onRevoke={() => end(() => clientAccessCancelPairing(openLink.id))}
                />
              ) : (
                <p role="status" className="text-sm">
                  {t("It was used, revoked or has expired.")}
                </p>
              )}
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
      {revoking && <RevokeDeviceDialog revocation={revoking} onClose={() => setRevoking(null)} />}
      {pairingDialog}
    </>
  );
}
