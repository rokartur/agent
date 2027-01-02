// An open device's Tools drawer, as T3 Code's: appearance, text size, accessibility, network, orientation, location,
// permissions, links, the app in front and push notifications. A section the device cannot take is not shown: the
// app says which it takes (`DeviceDetail.supports`), and refuses the rest.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";
import {
  deviceAction,
  deviceDetail,
  type DeviceAction,
  type DeviceDetail,
  type DeviceSummary,
  type Orientation,
  type Permission,
  type TextSize,
} from "./device-ipc";
import {
  LOCATION_PRESETS,
  ORIENTATIONS,
  TEXT_SIZES,
  parseLocation,
  permissions,
  rotated,
  validAppId,
  validUrl,
} from "./device-model";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

const detailKey = (host: string, device: string) => ["device-detail", host, device] as const;

/** What a device reports of itself: its settings, the app in front and what it takes. */
export function useDeviceDetail(host: string, device: string) {
  return useQuery({ queryKey: detailKey(host, device), queryFn: () => deviceDetail(host, device), staleTime: 5_000 });
}

/** The orientation each device was last turned to here; a device starts upright. */
const orientations = new Map<string, Orientation>();

/** Turns a device a quarter on. */
export function rotateDevice(host: string, device: string) {
  const key = `${host}/${device}`;
  const next = rotated(orientations.get(key));
  return deviceAction(host, device, { type: "set_orientation", value: next }).then((detail) => {
    orientations.set(key, next);
    return detail;
  });
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section aria-label={title} className="flex flex-col gap-2 border-b border-border py-3 last:border-b-0">
      <h3 className="text-xs font-medium uppercase tracking-wide text-secondary">{title}</h3>
      {children}
    </section>
  );
}

function Choice<T extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: T | null;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
}) {
  const t = useTranslation();
  return (
    <SelectRoot
      label={label}
      options={options.map((option) => ({ ...option, label: t(option.label) }))}
      value={value ?? ""}
      placeholder={label}
      onValueChange={(next) => onChange(next as T)}
    >
      <SelectControl>
        <SelectTrigger aria-label={label} className="w-full" />
        <SelectPopup />
      </SelectControl>
    </SelectRoot>
  );
}

export function DeviceTools({
  device,
  detail,
  onClose,
}: {
  device: DeviceSummary;
  detail: DeviceDetail;
  onClose: () => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const takes = (key: string) => detail.supports.includes(key);
  const ios = device.platform === "ios";
  const foreground = detail.foreground_app?.id ?? "";
  /** Runs one action at a time; the device's answer replaces what the drawer shows. */
  const act = async (action: DeviceAction) => {
    if (pending) return false;
    setPending(true);
    try {
      client.setQueryData(detailKey(device.host, device.id), await deviceAction(device.host, device.id, action));
      setError("");
      return true;
    } catch (failure) {
      setError(String(failure));
      return false;
    } finally {
      setPending(false);
    }
  };
  const settings = detail.settings;
  return (
    <aside aria-label={t("Device tools")} className="device-tools">
      <header className="flex items-center gap-2 pb-1">
        <h2 className="flex-1 text-sm font-medium">{t("Tools")}</h2>
        <button
          type="button"
          aria-label={t("Close tools")}
          title={t("Close tools")}
          onClick={onClose}
          className="rounded-md p-1 text-secondary hover:bg-surface-muted"
        >
          <Icon name="close" />
        </button>
      </header>
      {error && (
        <p role="alert" className="text-xs text-danger">
          {error}
        </p>
      )}
      {takes("set_appearance") && (
        <Section title={t("Appearance")}>
          <SegmentedControlRoot
            label={t("Appearance")}
            options={[
              { value: "light", label: t("Light") },
              { value: "dark", label: t("Dark") },
            ]}
            value={settings.appearance ?? ""}
            onValueChange={(value) => void act({ type: "set_appearance", value: value === "dark" ? "dark" : "light" })}
          >
            <SegmentedControlList />
          </SegmentedControlRoot>
        </Section>
      )}
      {takes("set_text_size") && (
        <Section title={t("Text size")}>
          <Choice<TextSize>
            label={t("Device text size")}
            value={settings.text_size}
            options={TEXT_SIZES}
            onChange={(value) => void act({ type: "set_text_size", value })}
          />
        </Section>
      )}
      {(takes("set_toggle:reduce_motion") || takes("set_toggle:increase_contrast")) && (
        <Section title={t("Accessibility")}>
          {takes("set_toggle:reduce_motion") && (
            <Switch
              label={t("Reduce Motion")}
              checked={!!settings.reduce_motion}
              onCheckedChange={(value) => void act({ type: "set_toggle", setting: "reduce_motion", value })}
            />
          )}
          {takes("set_toggle:increase_contrast") && (
            <Switch
              label={t("Increase Contrast")}
              checked={!!settings.increase_contrast}
              onCheckedChange={(value) => void act({ type: "set_toggle", setting: "increase_contrast", value })}
            />
          )}
        </Section>
      )}
      {takes("set_toggle:network_enabled") && (
        <Section title={t("Network")}>
          <Switch
            label={t("Wi-Fi and mobile data")}
            checked={settings.network_enabled !== false}
            onCheckedChange={(value) => void act({ type: "set_toggle", setting: "network_enabled", value })}
          />
        </Section>
      )}
      {takes("set_orientation") && (
        <Section title={t("Orientation")}>
          <Choice<Orientation>
            label={t("Rotate to…")}
            value={null}
            options={ORIENTATIONS}
            onChange={(value) => {
              void act({ type: "set_orientation", value }).then((done) => {
                if (done) orientations.set(`${device.host}/${device.id}`, value);
              });
            }}
          />
        </Section>
      )}
      {takes("set_location") && <LocationSection act={act} clear={takes("clear_location")} />}
      {takes("set_permission") && (
        <PermissionsSection ios={ios} platform={device.platform} foreground={foreground} act={act} />
      )}
      {takes("open_url") && <LinkSection act={act} />}
      {(takes("launch_app") || takes("terminate_app")) && <AppSection foreground={foreground} act={act} />}
      {takes("send_push") && <PushSection foreground={foreground} act={act} />}
    </aside>
  );
}

type Act = (action: DeviceAction) => Promise<boolean>;

function LocationSection({ act, clear }: { act: Act; clear: boolean }) {
  const t = useTranslation();
  const [latitude, setLatitude] = useState("");
  const [longitude, setLongitude] = useState("");
  const parsed = parseLocation(latitude, longitude);
  return (
    <Section title={t("Location")}>
      <Choice
        label={t("Location preset")}
        value={null}
        options={LOCATION_PRESETS.map((preset, index) => ({ value: String(index), label: preset.label }))}
        onChange={(value) => {
          const preset = LOCATION_PRESETS[Number(value)];
          if (!preset) return;
          setLatitude(String(preset.latitude));
          setLongitude(String(preset.longitude));
          void act({ type: "set_location", latitude: preset.latitude, longitude: preset.longitude });
        }}
      />
      <div className="flex gap-2">
        <Input
          label={t("Latitude")}
          value={latitude}
          inputMode="decimal"
          onChange={(event) => setLatitude(event.target.value)}
        />
        <Input
          label={t("Longitude")}
          value={longitude}
          inputMode="decimal"
          onChange={(event) => setLongitude(event.target.value)}
        />
      </div>
      <div className="flex gap-2">
        <Button size="sm" disabled={!parsed} onClick={() => parsed && void act({ type: "set_location", ...parsed })}>
          {t("Set")}
        </Button>
        {clear && (
          <Button size="sm" variant="ghost" onClick={() => void act({ type: "clear_location" })}>
            {t("Clear")}
          </Button>
        )}
      </div>
    </Section>
  );
}

function PermissionsSection({
  ios,
  platform,
  foreground,
  act,
}: {
  ios: boolean;
  platform: DeviceSummary["platform"];
  foreground: string;
  act: Act;
}) {
  const t = useTranslation();
  const [app, setApp] = useState("");
  const [permission, setPermission] = useState<Permission>("camera");
  const target = app.trim() || foreground;
  const decide = (decision: "grant" | "revoke" | "reset") =>
    void act({ type: "set_permission", app_id: target, permission, decision });
  return (
    <Section title={t("Permissions")}>
      <Input
        label={ios ? t("Bundle ID") : t("Package name")}
        placeholder={foreground || "com.example.app"}
        value={app}
        onChange={(event) => setApp(event.target.value)}
      />
      <Choice<Permission>
        label={t("Permission")}
        value={permission}
        options={permissions(platform)}
        onChange={setPermission}
      />
      <div className="flex gap-2">
        {(["grant", "revoke", "reset"] as const).map((decision) => (
          <Button
            key={decision}
            size="sm"
            variant="ghost"
            disabled={!validAppId(target)}
            onClick={() => decide(decision)}
          >
            {decision === "grant" ? t("Grant") : decision === "revoke" ? t("Revoke") : t("Reset")}
          </Button>
        ))}
      </div>
      {!target && <p className="text-xs text-secondary">{t("Open an app first.")}</p>}
    </Section>
  );
}

function LinkSection({ act }: { act: Act }) {
  const t = useTranslation();
  const [url, setUrl] = useState("");
  return (
    <Section title={t("Open link")}>
      <Input
        label={t("Link|address")}
        hideLabel
        placeholder={t("https://… or myapp://")}
        value={url}
        onChange={(event) => setUrl(event.target.value)}
      />
      <div>
        <Button size="sm" disabled={!validUrl(url)} onClick={() => void act({ type: "open_url", url: url.trim() })}>
          {t("Open")}
        </Button>
      </div>
    </Section>
  );
}

function AppSection({ foreground, act }: { foreground: string; act: Act }) {
  const t = useTranslation();
  const [app, setApp] = useState("");
  const target = app.trim() || foreground;
  return (
    <Section title={t("App")}>
      {foreground && <p className="truncate text-xs text-secondary">{t("In front: {app}", { app: foreground })}</p>}
      <Input
        label={t("App ID")}
        placeholder={foreground || "com.example.app"}
        value={app}
        onChange={(event) => setApp(event.target.value)}
      />
      <div className="flex gap-2">
        <Button
          size="sm"
          disabled={!validAppId(target)}
          onClick={() => void act({ type: "launch_app", app_id: target })}
        >
          {t("Relaunch")}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          disabled={!validAppId(target)}
          onClick={() => void act({ type: "terminate_app", app_id: target })}
        >
          {t("Terminate")}
        </Button>
      </div>
    </Section>
  );
}

function PushSection({ foreground, act }: { foreground: string; act: Act }) {
  const t = useTranslation();
  const [app, setApp] = useState("");
  const [payload, setPayload] = useState("");
  const target = app.trim() || foreground;
  return (
    <Section title={t("Push notification")}>
      <Input
        label={t("Bundle ID")}
        placeholder={foreground || "com.example.app"}
        value={app}
        onChange={(event) => setApp(event.target.value)}
      />
      <Textarea
        label={t("Alert text")}
        placeholder={t("Alert text, or a payload such as {example}", { example: '{"aps":{"alert":"Hi"}}' })}
        value={payload}
        onChange={(event) => setPayload(event.target.value)}
      />
      <div>
        <Button
          size="sm"
          disabled={!validAppId(target) || payload.trim() === ""}
          onClick={() => void act({ type: "send_push", app_id: target, payload })}
        >
          {t("Send")}
        </Button>
      </div>
    </Section>
  );
}
