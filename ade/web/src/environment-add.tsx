// Adding a computer and naming one. A computer on the tailnet is added by its Tailscale name and needs nothing else.
// A host reached over `ssh`, or a WSL distribution on Windows, is added by its route: it is checked and set up over
// that route, and listed as an environment once it has a Tailscale name.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { ENVIRONMENT_ICONS, EnvironmentIcon } from "./environment-icons";
import {
  environmentAddRoute,
  environmentDescribe,
  environmentSave,
  environmentSshHosts,
  environmentWslDistros,
  type EnvironmentsView,
  type HostView,
  type Route,
} from "./environment-ipc";
import { nameProblem, targetProblem } from "./environment-model";
import { useTranslation } from "./internationalization";

type Kind = "tailscale" | "ssh" | "wsl";

export function AddEnvironmentDialog({
  view,
  close,
  changed,
  check,
}: {
  view: EnvironmentsView;
  close: () => void;
  changed: (view: EnvironmentsView) => void;
  /** Checks the host just added by its route. */
  check: (id: string) => void;
}) {
  const t = useTranslation();
  const kinds: { kind: Kind; label: string }[] = [
    { kind: "tailscale", label: "Tailscale" },
    { kind: "ssh", label: "SSH" },
    ...(view.platform === "windows" ? [{ kind: "wsl" as const, label: "WSL" }] : []),
  ];
  const [kind, setKind] = useState<Kind>("tailscale");
  const [name, setName] = useState("");
  const [target, setTarget] = useState("");
  const [label, setLabel] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const sshHosts = useQuery({
    queryKey: ["environment-ssh-hosts"],
    queryFn: environmentSshHosts,
    enabled: kind === "ssh",
  });
  const distros = useQuery({
    queryKey: ["environment-wsl-distros"],
    queryFn: environmentWslDistros,
    enabled: kind === "wsl",
    retry: false,
  });
  const listed = new Set(view.hosts.map((host) => host.id));
  // The computers the listener rule would accept from, not yet in the list: one click adds them.
  const found = view.devices.filter((device) => device.admitted && device.desktop && !listed.has(device.name));
  const apply = async (work: () => Promise<void>) => {
    setSaving(true);
    try {
      await work();
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
    setSaving(false);
  };
  const keep = (machine: string) =>
    apply(async () => {
      changed(await environmentSave(machine));
      close();
    });
  const addRoute = (route: Route) =>
    apply(async () => {
      changed(await environmentAddRoute(route, label));
      check(route.kind === "ssh" ? `ssh:${route.target}` : `wsl:${route.distro}`);
    });
  const problem = kind === "tailscale" ? nameProblem(name) : kind === "ssh" ? targetProblem(target) : "";
  return (
    <Dialog open onOpenChange={(shown) => !shown && !saving && close()}>
      <DialogPopup className="w-[34rem] max-w-[94vw]">
        <DialogHeader title={t("Add environment")} />
        <DialogBody>
          <div className="grid gap-3">
            <div role="tablist" aria-label={t("How to reach it")} className="flex gap-1">
              {kinds.map((option) => (
                <Button
                  key={option.kind}
                  role="tab"
                  aria-selected={kind === option.kind}
                  size="sm"
                  variant={kind === option.kind ? "secondary" : "ghost"}
                  onClick={() => {
                    setKind(option.kind);
                    setError("");
                  }}
                >
                  {option.label}
                </Button>
              ))}
            </div>
            {kind === "tailscale" && (
              <form
                className="grid gap-3"
                onSubmit={(event) => {
                  event.preventDefault();
                  if (name.trim() && !problem) void keep(name.trim());
                }}
              >
                <p className="text-xs text-secondary">
                  {t(
                    "A computer signed in to your tailnet as you, running agent's listener. Your online computers are listed by themselves; adding one keeps it in the list while it is offline.",
                  )}
                </p>
                {found.length > 0 && (
                  <ul aria-label={t("Found on your tailnet")} className="grid gap-0.5">
                    {found.map((device) => (
                      <li key={device.name} className="flex items-center gap-2 text-sm">
                        <span className="min-w-0 flex-1 truncate">
                          {device.name}
                          <span className="ml-2 text-xs text-secondary">
                            {device.os}
                            {device.online ? "" : ` · ${t("offline")}`}
                          </span>
                        </span>
                        <Button
                          type="button"
                          size="sm"
                          variant="ghost"
                          disabled={saving}
                          onClick={() => void keep(device.name)}
                        >
                          {t("Add")}
                        </Button>
                      </li>
                    ))}
                  </ul>
                )}
                <Input
                  label={t("Tailscale machine name")}
                  placeholder="studio"
                  autoFocus
                  spellCheck={false}
                  value={name}
                  error={problem || undefined}
                  onChange={(event) => setName(event.target.value)}
                />
                <div className="flex justify-end gap-2">
                  <Button type="button" variant="ghost" onClick={close}>
                    {t("Cancel")}
                  </Button>
                  <Button type="submit" variant="primary" disabled={saving || !name.trim() || !!problem}>
                    {t("Add")}
                  </Button>
                </div>
              </form>
            )}
            {kind === "ssh" && (
              <form
                className="grid gap-3"
                onSubmit={(event) => {
                  event.preventDefault();
                  if (target.trim() && !problem) void addRoute({ kind: "ssh", target: target.trim() });
                }}
              >
                <p className="text-xs text-secondary">
                  {t(
                    "ssh is used to check the host and to install agent and its listener there. It forwards no port, and an unknown host key is shown for you to confirm. Threads then reach the host over your tailnet.",
                  )}
                </p>
                <Input
                  label={t("Host or SSH alias")}
                  placeholder="user@example.com"
                  autoFocus
                  spellCheck={false}
                  list="environment-ssh-aliases"
                  value={target}
                  error={problem || undefined}
                  onChange={(event) => setTarget(event.target.value)}
                />
                <datalist id="environment-ssh-aliases">
                  {sshHosts.data?.map((host) => (
                    <option key={host.alias} value={host.alias}>
                      {[host.user && `${host.user}@`, host.hostname, host.port && `:${host.port}`]
                        .filter(Boolean)
                        .join("")}
                    </option>
                  ))}
                </datalist>
                {sshHosts.data && sshHosts.data.length > 0 && (
                  <ul
                    aria-label={t("Hosts in ~/.ssh/config")}
                    className="flex max-h-28 flex-wrap gap-1 overflow-y-auto"
                  >
                    {sshHosts.data.map((host) => (
                      <li key={host.alias}>
                        <Button type="button" size="sm" variant="ghost" onClick={() => setTarget(host.alias)}>
                          {host.alias}
                        </Button>
                      </li>
                    ))}
                  </ul>
                )}
                <Input label={t("Name (optional)")} value={label} onChange={(event) => setLabel(event.target.value)} />
                <div className="flex justify-end gap-2">
                  <Button type="button" variant="ghost" onClick={close}>
                    {t("Cancel")}
                  </Button>
                  <Button type="submit" variant="primary" disabled={saving || !target.trim() || !!problem}>
                    {t("Add and check")}
                  </Button>
                </div>
              </form>
            )}
            {kind === "wsl" && (
              <div className="grid gap-3">
                <p className="text-xs text-secondary">
                  {t(
                    "A WSL distribution of this computer. agent and its listener are installed inside it; with Tailscale running in the distribution it becomes an environment like any other computer.",
                  )}
                </p>
                {distros.isError && (
                  <p role="alert" className="text-sm text-danger">
                    {String(distros.error)}
                  </p>
                )}
                {distros.data?.length === 0 && (
                  <p className="text-sm text-secondary">{t("No distribution is installed.")}</p>
                )}
                <ul aria-label={t("WSL distributions")} className="grid gap-0.5">
                  {distros.data?.map((distro) => (
                    <li key={distro.name} className="flex items-center gap-2 text-sm">
                      <span className="min-w-0 flex-1 truncate">
                        {distro.name}{" "}
                        <span className="ml-1 text-xs text-secondary">
                          WSL {distro.version} · {distro.state}
                          {distro.default ? ` · ${t("default")}` : ""}
                        </span>
                      </span>
                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={saving || distro.version !== "2"}
                        title={distro.version === "2" ? undefined : t("Tailscale and systemd need WSL 2.")}
                        onClick={() => void addRoute({ kind: "wsl", distro: distro.name })}
                      >
                        {t("Add and check")}
                      </Button>
                    </li>
                  ))}
                </ul>
                <div className="flex justify-end">
                  <Button variant="ghost" onClick={close}>
                    {t("Cancel")}
                  </Button>
                </div>
              </div>
            )}
            {error && (
              <p role="alert" className="text-sm break-words text-danger">
                {error}
              </p>
            )}
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** This device's name and icon for a host. */
export function DescribeDialog({
  host,
  close,
  changed,
}: {
  host: HostView;
  close: () => void;
  changed: (view: EnvironmentsView) => void;
}) {
  const t = useTranslation();
  const fallback = host.id.includes(":") ? host.id.slice(host.id.indexOf(":") + 1) : host.id;
  const [label, setLabel] = useState(host.label === fallback ? "" : host.label);
  const [icon, setIcon] = useState(host.icon);
  const [error, setError] = useState("");
  const save = async () => {
    try {
      changed(await environmentDescribe(host.id, label, icon));
      close();
    } catch (failure) {
      setError(String(failure));
    }
  };
  return (
    <Dialog open onOpenChange={(shown) => !shown && close()}>
      <DialogPopup className="w-[28rem] max-w-[94vw]">
        <DialogHeader
          title={t("Rename {name}", { name: host.label })}
          description={t("A name and an icon on this device. The computer keeps its Tailscale name.")}
        />
        <DialogBody>
          <form
            className="grid gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              void save();
            }}
          >
            <Input
              label={t("Name")}
              placeholder={fallback}
              autoFocus
              maxLength={64}
              value={label}
              onChange={(event) => setLabel(event.target.value)}
            />
            <div role="radiogroup" aria-label={t("Icon")} className="flex flex-wrap gap-1">
              {["", ...ENVIRONMENT_ICONS].map((name) => (
                <button
                  key={name || "default"}
                  type="button"
                  role="radio"
                  aria-checked={icon === name}
                  aria-label={name || t("Default icon")}
                  onClick={() => setIcon(name)}
                  className="rounded-md border border-transparent p-2 hover:bg-surface-muted aria-checked:border-accent aria-checked:bg-surface-muted focus-visible:outline-2 focus-visible:outline-accent"
                >
                  <EnvironmentIcon
                    name={name}
                    fallback={host.kind === "tailnet" ? "desktop" : host.kind === "wsl" ? "box" : "terminal"}
                  />
                </button>
              ))}
            </div>
            {error && (
              <p role="alert" className="text-sm break-words text-danger">
                {error}
              </p>
            )}
            <div className="flex justify-end gap-2">
              <Button type="button" variant="ghost" onClick={close}>
                {t("Cancel")}
              </Button>
              <Button type="submit" variant="primary">
                {t("Save")}
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
