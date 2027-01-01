// Settings → Devices, as T3 Code's: "Use devices", agent access apart from it, the device sources (this machine and
// machines over SSH) and the tools' versions. A machine over SSH is saved only after a connection test that passed;
// a failed test saves nothing. Expo Simulators and Simlock pools, which T3 Code also offers, are not offered here
// (`plans/ade-t3-evidence/devices.md`).
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import {
  DEVICE_QUERY,
  deviceConfigure,
  deviceHostRemove,
  deviceHostSave,
  deviceHostTest,
  deviceVersions,
  useDeviceState,
  type DeviceState,
  type HostSource,
  type HostSummary,
  type HostTest,
  type ToolVersion,
} from "./device-ipc";
import { hostStatus, platformName, sshDraftError, versionRows } from "./device-model";
import { useTranslation } from "./internationalization";

export function DeviceSettings() {
  const t = useTranslation();
  const client = useQueryClient();
  const state = useDeviceState();
  const [error, setError] = useState("");
  const [adding, setAdding] = useState(false);
  const [editing, setEditing] = useState<HostSource | null>(null);
  const view = state.data;
  // A change's own answer may be older than an event heard meanwhile, so the state is asked for again.
  const reread = () => void client.invalidateQueries({ queryKey: DEVICE_QUERY });
  const change = async (work: Promise<DeviceState>) => {
    try {
      await work;
      reread();
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
  };
  if (!view) {
    return state.isPending ? (
      <p role="status" className="text-sm text-secondary">
        {t("Reading device settings…")}
      </p>
    ) : (
      <p role="alert" className="text-sm text-danger">
        {String(state.error)}
      </p>
    );
  }
  const local = view.hosts.find((host) => host.kind === "local");
  return (
    <section aria-label={t("Devices")} className="flex flex-col gap-5">
      {view.notice && (
        <AlertRoot tone="danger">
          <AlertIcon />
          <AlertContent>
            <AlertTitle>The device settings could not be read</AlertTitle>
            <AlertDescription>{view.notice}</AlertDescription>
          </AlertContent>
        </AlertRoot>
      )}
      {error && (
        <p role="alert" className="text-sm text-danger">
          {error}
        </p>
      )}
      <div className="flex flex-col gap-3">
        <Switch
          label={t("Use devices")}
          checked={view.enabled}
          disabled={!!view.notice}
          onCheckedChange={(enabled) => void change(deviceConfigure({ enabled, onboarding_completed: true }))}
        />
        <p className="text-sm text-secondary">
          Shows iOS Simulators, Android Emulators and connected Android phones in a thread's Device panel. While it is
          off, no device tool runs and nothing is listed.
        </p>
        <Switch
          label={t("Agents can use devices")}
          checked={view.agent_access}
          disabled={!view.enabled || !!view.notice}
          onCheckedChange={(agent_access) => void change(deviceConfigure({ agent_access }))}
        />
        <p className="text-sm text-secondary">
          New agent sessions can open and drive these devices with device_list, device_open, device_screenshot,
          device_input and device_close. It applies when the agent session next starts, such as in a new thread. Turning
          devices on does not turn this on, and turning them off turns it off.
        </p>
      </div>
      <div className="flex flex-col gap-2">
        <div className="flex items-center gap-2">
          <h3 className="flex-1 text-sm font-medium">{t("Device sources")}</h3>
          {!adding && !editing && (
            <Button size="sm" variant="secondary" disabled={!!view.notice} onClick={() => setAdding(true)}>
              Add source
            </Button>
          )}
        </div>
        <ul className="flex flex-col divide-y divide-border rounded-panel border border-border bg-surface">
          {local && (
            <SourceRow
              host={local}
              title={t("Local simulators")}
              detail="Simulators and emulators installed on this environment's machine."
            />
          )}
          {view.sources.map((source) => {
            const host = view.hosts.find((entry) => entry.id === source.id);
            return (
              <SourceRow
                key={source.id}
                host={host}
                title={source.label}
                detail={`Machine over SSH · ${source.target}${source.port ? `:${source.port}` : ""}`}
                onEdit={() => setEditing(source)}
                onRemove={() => void change(deviceHostRemove(source.id))}
              />
            );
          })}
        </ul>
        {(adding || editing) && (
          <SshSourceEditor
            source={editing}
            onDone={(next) => {
              if (next) reread();
              setAdding(false);
              setEditing(null);
            }}
          />
        )}
      </div>
      <Versions enabled={view.enabled} hosts={view.hosts} />
    </section>
  );
}

function SourceRow({
  host,
  title,
  detail,
  onEdit,
  onRemove,
}: {
  host: HostSummary | undefined;
  title: string;
  detail: string;
  onEdit?: () => void;
  onRemove?: () => void;
}) {
  const t = useTranslation();
  return (
    <li className="flex flex-col gap-1 px-3 py-2">
      <div className="flex items-center gap-2">
        <span className="flex-1 truncate text-sm">{title}</span>
        {host && (
          <Badge size="sm" tone={host.status === "failed" ? "danger" : host.status === "ready" ? "success" : "neutral"}>
            {hostStatus(host)}
          </Badge>
        )}
        {onEdit && (
          <Button size="sm" variant="ghost" aria-label={`Edit ${title}`} onClick={onEdit}>
            {t("Edit")}
          </Button>
        )}
        {onRemove && (
          <Button size="sm" variant="ghost" aria-label={t("Remove {name}", { name: title })} onClick={onRemove}>
            {t("Remove")}
          </Button>
        )}
      </div>
      <p className="text-xs text-secondary">{detail}</p>
      {host?.status === "failed" && host.detail && <p className="text-xs text-danger">{host.detail}</p>}
      {host?.status === "ready" && (
        <p className="text-xs text-secondary">
          {host.platforms
            .map(
              (platform) => `${platformName(platform.platform)} ${platform.available ? "available" : "not available"}`,
            )
            .join(" · ")}
        </p>
      )}
    </li>
  );
}

/** "Machine over SSH": a name, a destination and optionally a port and key file; "Test connection" must pass before
 * "Save host" does anything. */
function SshSourceEditor({
  source,
  onDone,
}: {
  source: HostSource | null;
  onDone: (state: DeviceState | null) => void;
}) {
  const t = useTranslation();
  const [draft, setDraft] = useState({
    label: source?.label ?? "",
    target: source?.target ?? "",
    port: source?.port ? String(source.port) : "",
    identity: source?.identity_file ?? "",
  });
  const [test, setTest] = useState<HostTest | null>(null);
  const [testing, setTesting] = useState(false);
  const [error, setError] = useState("");
  const problem = sshDraftError(draft);
  const edit = (field: keyof typeof draft) => (event: { target: { value: string } }) => {
    setDraft({ ...draft, [field]: event.target.value });
    // A changed field needs a new test.
    setTest(null);
  };
  const run = async () => {
    setTesting(true);
    setError("");
    try {
      setTest(
        await deviceHostTest({
          kind: "ssh",
          id: source?.id ?? "",
          label: draft.label.trim(),
          target: draft.target.trim(),
          port: draft.port.trim() ? Number(draft.port) : null,
          identity_file: draft.identity.trim() || null,
        }),
      );
    } catch (failure) {
      setError(String(failure));
    }
    setTesting(false);
  };
  const save = async () => {
    if (!test?.ticket) return;
    try {
      onDone(await deviceHostSave(test.ticket));
    } catch (failure) {
      setError(String(failure));
    }
  };
  return (
    <form
      aria-label={source ? "Edit device host" : "Add device host"}
      className="flex flex-col gap-3 rounded-panel border border-border bg-surface p-3"
      onSubmit={(event) => {
        event.preventDefault();
        void run();
      }}
    >
      <h4 className="text-sm font-medium">Machine over SSH</h4>
      <Input label={t("Name")} value={draft.label} onChange={edit("label")} />
      <Input label="SSH target" placeholder="user@host or SSH alias" value={draft.target} onChange={edit("target")} />
      <div className="flex gap-2">
        <Input
          label="Port"
          placeholder="SSH config default"
          inputMode="numeric"
          value={draft.port}
          onChange={edit("port")}
        />
        <Input label="Identity file" placeholder="Optional" value={draft.identity} onChange={edit("identity")} />
      </div>
      <p className="text-xs text-secondary">
        SSH from this computer must log in without a prompt, with your ssh agent or the key file. Nothing is installed
        there: its Xcode and Android SDK do the work.
      </p>
      {problem && draft.target !== "" && <p className="text-xs text-warning">{problem}</p>}
      {test && (
        <ul aria-label="Connection checks" className="flex flex-col gap-1 text-xs">
          {test.checks.map((check) => (
            <li key={check.name} className={check.ok ? "text-success" : "text-danger"}>
              {check.ok ? "✓" : "✗"} {check.name}: {check.detail}
            </li>
          ))}
        </ul>
      )}
      {test && !test.ok && test.error && (
        <p role="alert" className="text-xs text-danger">
          {test.error}
        </p>
      )}
      {test?.ok && (
        <p role="status" className="text-xs text-success">
          Connection checks passed
        </p>
      )}
      {error && (
        <p role="alert" className="text-xs text-danger">
          {error}
        </p>
      )}
      <div className="flex gap-2">
        <Button type="submit" size="sm" variant="secondary" disabled={!!problem || testing}>
          {testing ? "Testing connection" : "Test connection"}
        </Button>
        <Button type="button" size="sm" variant="primary" disabled={!test?.ticket} onClick={() => void save()}>
          Save host
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={() => onDone(null)}>
          {t("Cancel")}
        </Button>
      </div>
    </form>
  );
}

/** "Check versions": each host's Xcode, adb, Android Emulator and iOS input tool. */
function Versions({ enabled, hosts }: { enabled: boolean; hosts: HostSummary[] }) {
  const t = useTranslation();
  const [versions, setVersions] = useState<ToolVersion[] | null>(null);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState("");
  const check = async () => {
    setChecking(true);
    try {
      setVersions(await deviceVersions());
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
    setChecking(false);
  };
  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center gap-2">
        <h3 className="flex-1 text-sm font-medium">Versions</h3>
        <Button size="sm" variant="secondary" disabled={!enabled || checking} onClick={() => void check()}>
          {checking ? t("Checking…") : "Check versions"}
        </Button>
      </div>
      {error && (
        <p role="alert" className="text-xs text-danger">
          {error}
        </p>
      )}
      {!versions && !error && <p className="text-xs text-secondary">Versions have not been checked.</p>}
      {versions &&
        hosts.map((host) => (
          <table key={host.id} aria-label={`Versions on ${host.label}`} className="w-full text-xs">
            <caption className="py-1 text-left text-secondary">{host.label}</caption>
            <tbody>
              {versionRows(versions, host.id).map((row) => (
                <tr key={row.tool} className="border-t border-border">
                  <th scope="row" className="py-1 pr-3 text-left font-normal">
                    {row.name}
                  </th>
                  <td className="py-1 text-secondary" title={row.path ?? undefined}>
                    {row.version ?? (row.path ? "Version unknown" : "Not installed")}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        ))}
    </div>
  );
}
