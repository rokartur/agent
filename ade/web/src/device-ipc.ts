// The Device panel's commands, `ade/tauri/src/devices.rs`. No device tool runs until `deviceConfigure` turns devices
// on. A device streams only while a panel shows it: `openDeviceStream` starts its stream and `stop` ends it, which
// never powers the device off.
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import type {
  DeviceAction,
  DeviceConfigure_Deserialize,
  DeviceDetail_Serialize,
  DeviceInput,
  DeviceSession_Serialize,
  DeviceState_Serialize,
  HostConfig_Deserialize,
  HostConfig_Serialize,
  HostSummary_Serialize,
  HostTest_Serialize,
  PlatformAvailability_Serialize,
  Screenshot_Serialize,
  StreamEvent_Serialize,
  ToolVersion_Serialize,
} from "./device-bindings";
import { decodeFrame, type Frame } from "./device-model";

// Rust only sends these, so the page reads them as Rust writes them: every field present.
export type DeviceState = DeviceState_Serialize;
export type DeviceSession = DeviceSession_Serialize;
export type DeviceDetail = DeviceDetail_Serialize;
export type HostSummary = HostSummary_Serialize;
export type HostSource = HostConfig_Serialize;
export type HostTest = HostTest_Serialize;
export type PlatformAvailability = PlatformAvailability_Serialize;
export type Screenshot = Screenshot_Serialize;
export type StreamEvent = StreamEvent_Serialize;
export type ToolVersion = ToolVersion_Serialize;
export type { DeviceAction, DeviceInput };
export type {
  Appearance,
  DeviceButton,
  DeviceKey,
  DeviceSummary,
  Orientation,
  Permission,
  Platform,
  TextSize,
} from "./device-bindings";

/** The app's event when the state changed; the page reads `deviceState` again. */
export const DEVICE_EVENT = "device-state";
export const DEVICE_QUERY = ["devices"] as const;

/** The settings, hosts, devices and open devices. Runs no device tool. */
export const deviceState = () => invoke<DeviceState>("device_state");
export const deviceConfigure = (change: DeviceConfigure_Deserialize) =>
  invoke<DeviceState>("device_configure", { change });
/** Lists the devices of every host, or of `host`. */
export const deviceRefresh = (host?: string) => invoke<DeviceState>("device_refresh", { host: host ?? null });
/** Opens a device in `thread`'s panel, starting it when it is off. */
export const deviceOpen = (thread: string, host: string, device: string) =>
  invoke<DeviceSession>("device_open", { thread, host, device, boot: true });
/** Closes `thread`'s device, or all of them. The device keeps running unless `shutdown`. */
export const deviceClose = (thread: string, host?: string, device?: string, shutdown = false) =>
  invoke<DeviceState>("device_close", { thread, host: host ?? null, device: device ?? null, shutdown });
/** Turns a simulator or emulator off. A phone is never powered off. */
export const deviceShutdown = (host: string, device: string) =>
  invoke<DeviceState>("device_shutdown", { host, device });
export const deviceInput = (host: string, device: string, input: DeviceInput) =>
  invoke<void>("device_input", { host, device, input });
export const deviceAction = (host: string, device: string, action: DeviceAction) =>
  invoke<DeviceDetail>("device_action", { host, device, action });
export const deviceDetail = (host: string, device: string) => invoke<DeviceDetail>("device_detail", { host, device });
/** Saves the screen as a PNG in Downloads. */
export const deviceScreenshot = (host: string, device: string) =>
  invoke<Screenshot>("device_screenshot", { host, device });
export const deviceVersions = () => invoke<ToolVersion[]>("device_versions");
/** Logs in to a host once and says what it can run. A passed test carries the ticket `deviceHostSave` takes. */
export const deviceHostTest = (host: HostConfig_Deserialize) => invoke<HostTest>("device_host_test", { host });
export const deviceHostSave = (ticket: string) => invoke<DeviceState>("device_host_save", { ticket });
export const deviceHostRemove = (id: string) => invoke<DeviceState>("device_host_remove", { id });

/** The device state, read again whenever the app says it changed. */
export function useDeviceState() {
  const client = useQueryClient();
  useEffect(() => {
    let gone = false;
    let unlisten: (() => void) | undefined;
    void listen(DEVICE_EVENT, () => void client.invalidateQueries({ queryKey: DEVICE_QUERY })).then((stop) => {
      if (gone) stop();
      else unlisten = stop;
    });
    return () => {
      gone = true;
      unlisten?.();
    };
  }, [client]);
  return useQuery({ queryKey: DEVICE_QUERY, queryFn: deviceState });
}

export type DeviceStream = { ready: Promise<number>; stop: () => void };

/** Streams an opened device's screen: each new image as a `Frame`, and what the stream says beside them. */
export function openDeviceStream(
  thread: string,
  host: string,
  device: string,
  onFrame: (frame: Frame) => void,
  onEvent: (event: StreamEvent) => void,
): DeviceStream {
  const frames = new Channel<ArrayBuffer>();
  frames.onmessage = (buffer) => {
    const frame = decodeFrame(buffer);
    if (frame) onFrame(frame);
  };
  const events = new Channel<StreamEvent>();
  events.onmessage = onEvent;
  let stream: number | null = null;
  let stopped = false;
  const ready = invoke<number>("device_stream_start", { thread, host, device, frames, events }).then((id) => {
    stream = id;
    if (stopped) void invoke("device_stream_stop", { stream: id });
    return id;
  });
  return {
    ready,
    stop() {
      if (stopped) return;
      stopped = true;
      if (stream !== null) void invoke("device_stream_stop", { stream });
    },
  };
}
