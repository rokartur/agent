// Settings → Client access: the owner turns it on, declares the addresses devices use, pairs a device with a
// one-time code shown as a link, a QR code and the code itself, and sees and revokes the paired devices
// (`plans/ade-t3-evidence/client-access.md`). A change that ends live connections is asked about first. A pairing's
// code lives in this component's state while its dialog is open, and nowhere else in the page.
import { environmentTailscaleHttps } from "./environment-ipc";
import { PairedTerminals } from "./paired-terminals";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQueryClient } from "@tanstack/react-query";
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
  clientAccessRevoke,
  clientAccessRevokeAll,
  clientAccessSetNetworks,
  clientAccessSetPort,
  clientAccessTicket,
  useClientAccess,
  type ClientAccessView,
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
  AccessSwitch,
  Addresses,
  ClientRow,
  Confirm,
  NetworkAccess,
  NetworkChoice,
  PairingForm,
  PairingRow,
  PortField,
  Ticket,
} from "./client-access-views";
import { useTranslation } from "./internationalization";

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
): { title: string; note: string; action: string; danger: boolean } {
  switch (change.kind) {
    case "terminals":
      return change.enabled
        ? {
            title: "Allow terminal pairing?",
            note: "Devices with a dedicated terminal link can read sessions and run shell commands as your user. Existing devices keep their current permissions.",
            action: "Allow terminal pairing",
            danger: true,
          }
        : {
            title: "Turn off terminal access?",
            note: "Terminal links and terminal grants will stop working. Pair those devices again to restore access.",
            action: "Turn off",
            danger: true,
          };
    case "on":
      return { title: "Turn on client access?", note: switchNote(view, true), action: "Turn on", danger: false };
    case "off":
      return { title: "Turn off client access?", note: switchNote(view, false), action: "Turn off", danger: true };
    case "network":
      return {
        title: view.network.enabled ? "Allow this network?" : "Turn on network access?",
        note: networkNote(
          view,
          change.offered.filter((address) => change.chosen.includes(address.network)),
        ),
        action: view.network.enabled ? "Allow this network" : "Turn on",
        danger: true,
      };
    case "network-off":
      return { title: "Turn off network access?", note: networkOffNote(view), action: "Turn off", danger: true };
    case "port":
      return {
        title: "Change the port?",
        note: portNote(view, change.port),
        action: "Restart on the new port",
        danger: true,
      };
    case "remove":
      return {
        title: "Remove this address?",
        note: removeAddressNote(view, change.origin),
        action: "Remove",
        danger: true,
      };
    case "revoke-all":
      return {
        title: "Revoke every device?",
        note: "Every paired device stops working with this, what they have open ends, and every waiting pairing link is cancelled. Each device has to be paired again.",
        action: "Revoke all",
        danger: true,
      };
  }
}

export type PairReview = { label: string; scopes: Scope[]; address: string };
export function ClientAccessSettings({ review, close }: { review?: PairReview; close?: () => void } = {}) {
  const t = useTranslation();
  const client = useQueryClient();
  const state = useClientAccess();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [portText, setPortText] = useState("");
  const [portError, setPortError] = useState("");
  const [addressText, setAddressText] = useState("");
  const [change, setChange] = useState<Asked | null>(null);
  const [changeError, setChangeError] = useState("");
  const [renaming, setRenaming] = useState<{ id: string; text: string } | null>(null);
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
      setError("Could not copy. Select the text and copy it yourself.");
    }
  };

  if (!view) {
    if (review)
      return (
        <Dialog open onOpenChange={(shown) => !shown && closePairing()}>
          <DialogPopup>
            <DialogHeader title="Review pairing request" />
            <DialogBody>
              {state.isPending ? t("Reading client access…") : String(state.error)}
              <Button onClick={closePairing}>{t("Cancel")}</Button>
            </DialogBody>
          </DialogPopup>
        </Dialog>
      );
    return state.isPending ? (
      <p role="status" className="text-sm text-secondary">
        {t("Reading client access…")}
      </p>
    ) : (
      <p role="alert" className="text-sm text-danger">
        {String(state.error)}
      </p>
    );
  }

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
    const parsed = parsePort(portText);
    if ("error" in parsed) return setPortError(parsed.error);
    setPortError("");
    if (parsed.port === view.port) return setPortText("");
    // Nothing is connected to a server that does not run: the port is set without asking.
    if (!view.running) return void run(() => clientAccessSetPort(parsed.port)).then((done) => done && setPortText(""));
    setChangeError("");
    setChange({ kind: "port", port: parsed.port });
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
  const showLink = async (id: string) => {
    setBusy(true);
    try {
      setCopied(null);
      setPairing({ step: "ticket", ticket: await clientAccessTicket(id) });
      setError("");
    } catch (failure) {
      setError(String(failure));
      void client.invalidateQueries({ queryKey: CLIENT_ACCESS_QUERY });
    } finally {
      setBusy(false);
    }
  };
  const question = change && asked(view, change);

  const pairingDialog = pairing && (
    <Dialog open onOpenChange={(shown) => !shown && !busy && closePairing()}>
      <DialogPopup className="w-[32rem] max-w-[94vw]">
        <DialogHeader
          title={
            pairing.step === "form"
              ? pairing.terminal
                ? "Create terminal link"
                : review
                  ? "Review pairing request"
                  : "Create pairing link"
              : "Pair a device"
          }
          description={
            pairing.step === "form"
              ? "Generate a one-time link that another device can use to pair with this computer as an authorized client."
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
    <section aria-label={t("Client access")} className="flex flex-col gap-5">
      {error && (
        <p role="alert" className="text-sm break-words text-danger">
          {error}
        </p>
      )}
      <AccessSwitch
        view={view}
        busy={busy}
        onToggle={(enabled) => {
          setChangeError("");
          setChange({ kind: enabled ? "on" : "off" });
        }}
        onCopy={(text) => void copy(text)}
      />
      <NetworkAccess
        view={view}
        busy={busy}
        onToggle={(enabled) => {
          setChangeError("");
          const offered = view.network.addresses;
          setChange(
            enabled ? { kind: "network", offered, chosen: suggestedNetworks(offered) } : { kind: "network-off" },
          );
        }}
        onAllow={(address) => {
          setChangeError("");
          setChange({ kind: "network", offered: [address], chosen: [address.network] });
        }}
        onCopy={(text) => void copy(text)}
      />
      <section aria-label="Terminal access" className="flex flex-wrap items-center gap-2">
        <div className="min-w-0 flex-1">
          <h3 className="text-sm font-medium">Terminal access</h3>
          <p className="text-sm text-secondary">
            Only devices paired with a terminal link can run commands. Use HTTPS or a local connection.
          </p>
        </div>
        <Button
          size="sm"
          variant="secondary"
          disabled={busy || view.locked || (!view.running && !view.terminals)}
          onClick={() => {
            setChangeError("");
            setChange({ kind: "terminals", enabled: !view.terminals });
          }}
        >
          {view.terminals ? "Turn off terminal access" : "Allow terminal pairing"}
        </Button>
        {view.terminals && (
          <Button
            size="sm"
            variant="secondary"
            disabled={busy || view.locked || !view.running}
            onClick={() => openPairing(true)}
          >
            Create terminal link
          </Button>
        )}
      </section>
      {view.terminals && <PairedTerminals />}
      <PortField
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
      <Addresses
        view={view}
        text={addressText}
        busy={busy}
        onText={setAddressText}
        onSuggest={() => void suggestAddress()}
        onAdd={() => void run(() => clientAccessAddAddress(addressText)).then((done) => done && setAddressText(""))}
        onRemove={(origin) => {
          setChangeError("");
          setChange({ kind: "remove", origin });
        }}
        onCopy={(text) => void copy(text)}
      />
      <div className="flex flex-col gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <h3 id="authorized-clients" className="flex-1 text-sm font-medium">
            {t("Authorized clients")}
          </h3>
          <Button
            size="sm"
            variant="ghost"
            disabled={busy || view.locked || (view.clients.length === 0 && view.pairings.length === 0)}
            onClick={() => {
              setChangeError("");
              setChange({ kind: "revoke-all" });
            }}
          >
            Revoke all
          </Button>
          <Button
            size="sm"
            variant="primary"
            disabled={busy || view.locked || !view.running}
            onClick={() => openPairing()}
          >
            Create link
          </Button>
        </div>
        {!view.running && <p className="text-sm text-secondary">Turn client access on to pair a device.</p>}
        {view.clients.length === 0 && view.pairings.length === 0 ? (
          <p className="text-sm text-secondary">No pairing links or paired devices.</p>
        ) : (
          <ul
            aria-label={t("Authorized clients")}
            className="flex flex-col divide-y divide-border rounded-lg border border-border"
          >
            {view.pairings.map((waiting) => (
              <PairingRow
                key={waiting.id}
                pairing={waiting}
                view={view}
                busy={busy}
                onShow={() => void showLink(waiting.id)}
                onCancel={() => void run(() => clientAccessCancelPairing(waiting.id))}
              />
            ))}
            {view.clients.map((paired) => (
              <ClientRow
                key={paired.id}
                client={paired}
                view={view}
                busy={busy}
                renaming={renaming?.id === paired.id ? renaming.text : null}
                onRenameText={(text) => setRenaming({ id: paired.id, text })}
                onRename={() => setRenaming({ id: paired.id, text: paired.label })}
                onRenameDone={(save) => {
                  if (!save || !renaming) return setRenaming(null);
                  void run(() => clientAccessRename(paired.id, renaming.text.trim())).then(
                    (done) => done && setRenaming(null),
                  );
                }}
                onRevoke={() => void run(() => clientAccessRevoke(paired.id))}
              />
            ))}
          </ul>
        )}
        <p className="text-sm text-secondary">
          A revoked device loses access with the click. A device unused for {view.idle_days} days has to pair again.
        </p>
      </div>
      {change && question && (
        <Dialog open onOpenChange={(shown) => !shown && !busy && setChange(null)}>
          <DialogPopup className="w-[30rem] max-w-[94vw]">
            <DialogHeader title={question.title} />
            <DialogBody>
              <Confirm
                note={question.note}
                action={busy ? "Working…" : question.action}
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
      {pairingDialog}
    </section>
  );
}
