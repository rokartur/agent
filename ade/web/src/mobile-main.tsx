// The paired device's entry (mobile.html). It installs the device's IPC before any shared module can call `invoke`:
// everything that renders, the shared session views included, is imported only afterwards.
import { buildOf, createCrashLog, deviceStorage } from "./mobile-crash";
import { createMobileIpc, installMobileIpc } from "./mobile-ipc";
import { createOffline } from "./mobile-offline";
import { takePairingCode, untrustedCertificate } from "./mobile-pairing";
import { enterSends } from "./mobile-prefs";
import { setRuntime, updateRuntime } from "./mobile-runtime";
import { indexedStore, memoryStore, type MobileStore } from "./mobile-store";
import { createTransport } from "./mobile-transport";

const transport = createTransport();
const build = buildOf(import.meta.url);
const crash = createCrashLog(deviceStorage(), { version: transport.known?.host.version ?? "", build });
crash.begin();
window.addEventListener("error", (event) => crash.error("error", event.error ?? new Error(String(event.message))));
window.addEventListener("unhandledrejection", (event) => crash.error("rejection", event.reason));
window.addEventListener("pagehide", () => crash.left());

installPolyfills();

// The code must leave the address before anything else can read, log or bookmark it.
const code = takePairingCode(location, history);

addEventListener("online", () => transport.wake());
addEventListener("offline", () => transport.lost());
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") transport.wake();
});

// Not top-level await: the bundler may put this module in the file the screens import, and a dynamic import of a
// module that waits on its importer never settles. A failure here reaches the crash log as a rejection.
void boot();

async function boot() {
  const store: MobileStore =
    (await Promise.race([indexedStore(), new Promise<null>((resolve) => setTimeout(() => resolve(null), 3000))])) ??
    memoryStore();
  const offline = createOffline(store);
  const ipc = createMobileIpc({ transport, offline, enterSends });
  installMobileIpc(ipc);
  setRuntime({ transport, offline, ipc, crash, build, certificate: "unknown", code, durable: store.durable });
  if (transport.known && !code) transport.start();
  void registerServiceWorker();
  const { mount } = await import("./mobile-app");
  mount(document.getElementById("root")!);
}

async function registerServiceWorker() {
  if (!("serviceWorker" in navigator) || !isSecureContext) return;
  try {
    await navigator.serviceWorker.register("/mobile-sw.js", { scope: "/" });
    if (location.protocol === "https:") updateRuntime({ certificate: "trusted" });
  } catch (error) {
    if (untrustedCertificate(error, location.protocol)) updateRuntime({ certificate: "untrusted" });
  }
}

/** What the shared modules use from newer browsers than some phones run: `Uint8Array` to and from base64. */
function installPolyfills() {
  const proto = Uint8Array.prototype as Uint8Array & { toBase64?: () => string };
  if (!proto.toBase64) {
    Object.defineProperty(Uint8Array.prototype, "toBase64", {
      configurable: true,
      writable: true,
      value(this: Uint8Array) {
        let binary = "";
        for (let index = 0; index < this.length; index += 0x8000) {
          binary += String.fromCharCode(...this.subarray(index, index + 0x8000));
        }
        return btoa(binary);
      },
    });
  }
  const statics = Uint8Array as unknown as { fromBase64?: (data: string) => Uint8Array };
  if (!statics.fromBase64) {
    Object.defineProperty(Uint8Array, "fromBase64", {
      configurable: true,
      writable: true,
      value(data: string) {
        const binary = atob(data);
        const bytes = new Uint8Array(binary.length);
        for (let index = 0; index < binary.length; index++) bytes[index] = binary.charCodeAt(index);
        return bytes;
      },
    });
  }
}
