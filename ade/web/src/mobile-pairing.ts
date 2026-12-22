// Pairing a phone with the computer that serves this page (MOB-01): the one-time code from the computer's link or
// QR code, the device's name the computer lists, and what the address says about the connection's safety. The code
// never stays in the address bar, the history or a log.

/** The pairing code the link carries, as T3's `#token=` or `?token=`. */
export function codeOf(url: URL): string | null {
  const fromHash = new URLSearchParams(url.hash.replace(/^#/, "")).get("token");
  const code = fromHash ?? url.searchParams.get("token");
  const trimmed = code?.trim();
  return trimmed ? trimmed : null;
}

/** Takes the code out of the address at once, so neither a reload, a bookmark nor the history keeps it. */
export function takePairingCode(
  location: Pick<Location, "href">,
  history: Pick<History, "replaceState" | "state">,
): string | null {
  const url = new URL(location.href);
  const code = codeOf(url);
  if (!code) return null;
  url.searchParams.delete("token");
  const hash = new URLSearchParams(url.hash.replace(/^#/, ""));
  hash.delete("token");
  url.hash = hash.toString();
  history.replaceState(history.state, "", url.pathname + url.search + (url.hash || ""));
  return code;
}

/** Only an origin can be a shortcut. Never store or forward pairing codes, session paths or credentials. */
export function computerOrigin(text: string, current: string): string | null {
  try {
    const url = new URL(text.trim());
    if (url.protocol !== "https:" && url.protocol !== "http:") return null;
    if (url.username || url.password || url.search || url.hash || url.origin === current) return null;
    if (url.pathname !== "/" && url.pathname !== "/mobile.html") return null;
    return url.origin;
  } catch {
    return null;
  }
}

export type PairingInput =
  | { kind: "code"; code: string }
  | { kind: "elsewhere"; origin: string; code: string }
  | { kind: "invalid"; message: string };

/** What the user typed or pasted: a code, or a pairing link for this address or another. */
export function parsePairingInput(text: string, origin: string): PairingInput {
  const value = text.trim();
  if (!value) return { kind: "invalid", message: "Enter the code the computer shows." };
  if (/^[a-z][a-z0-9+.-]*:\/\//i.test(value)) {
    let url: URL;
    try {
      url = new URL(value);
    } catch {
      return { kind: "invalid", message: "This is not a pairing link." };
    }
    const code = codeOf(url);
    if (!code) return { kind: "invalid", message: "This link carries no pairing code." };
    if (url.origin !== origin) return { kind: "elsewhere", origin: url.origin, code };
    return { kind: "code", code };
  }
  if (!/^[A-Za-z0-9_-]{6,128}$/.test(value.replaceAll(" ", ""))) {
    return { kind: "invalid", message: "A pairing code has letters and digits only." };
  }
  return { kind: "code", code: value.replaceAll(" ", "") };
}

/** A name for the computer's list of devices: the kind of device and browser, nothing that names the person. */
export function deviceLabel(userAgent: string, touch = false) {
  const ua = userAgent;
  const device = /iPad/.test(ua)
    ? "iPad"
    : /iPhone/.test(ua)
      ? "iPhone"
      : /Android/.test(ua)
        ? /Mobile/.test(ua)
          ? "Android phone"
          : "Android tablet"
        : /Macintosh/.test(ua)
          ? touch
            ? "iPad"
            : "Mac"
          : /Windows/.test(ua)
            ? "Windows"
            : /CrOS/.test(ua)
              ? "Chromebook"
              : /Linux/.test(ua)
                ? "Linux"
                : "Browser";
  const browser = /EdgA?\//.test(ua)
    ? "Edge"
    : /Firefox|FxiOS/.test(ua)
      ? "Firefox"
      : /SamsungBrowser/.test(ua)
        ? "Samsung Internet"
        : /CriOS|Chrome\//.test(ua)
          ? "Chrome"
          : /Safari\//.test(ua)
            ? "Safari"
            : "";
  return browser ? `${device} · ${browser}` : device;
}

export type Security =
  /** HTTPS with a certificate this browser trusts: the page could not have loaded otherwise. */
  | "https"
  /** This device itself. */
  | "loopback"
  /** A Tailscale address: WireGuard encrypts the traffic between the devices. */
  | "tailnet"
  /** A home or office network over plain HTTP: anyone on it could read the traffic. */
  | "lan"
  /** Any other address over plain HTTP. */
  | "public";

const PRIVATE = [
  /^10\./,
  /^192\.168\./,
  /^172\.(1[6-9]|2\d|3[01])\./,
  /^169\.254\./,
  /^\[?f[cd][0-9a-f]{2}:/i,
  /^\[?fe80:/i,
  /\.local$/i,
  /\.lan$/i,
  /\.home\.arpa$/i,
];

export function securityOf(url: Pick<URL, "protocol" | "hostname">): Security {
  const host = url.hostname.toLowerCase();
  if (host === "localhost" || host.endsWith(".localhost") || host.startsWith("127.") || host === "[::1]")
    return "loopback";
  if (url.protocol === "https:") return "https";
  // 100.64.0.0/10 is the shared address space Tailscale gives its devices; MagicDNS names end in ts.net.
  const tailnet = /^100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\./.test(host) || host.endsWith(".ts.net");
  if (tailnet) return "tailnet";
  return PRIVATE.some((pattern) => pattern.test(host)) ? "lan" : "public";
}

export const SECURITY_NOTES: Record<Security, string | null> = {
  https: null,
  loopback: null,
  tailnet: null,
  lan: "This connection is not encrypted: others on this network could read your sessions. Use the HTTPS or Tailscale address the computer shows.",
  public:
    "This connection is not encrypted and crosses networks you do not control. Pair over HTTPS or Tailscale instead.",
};

export type Platform = "android" | "ios" | "other";

export function platformOf(userAgent: string, touch = false): Platform {
  if (/Android/.test(userAgent)) return "android";
  if (/iPhone|iPad|iPod/.test(userAgent) || (/Macintosh/.test(userAgent) && touch)) return "ios";
  return "other";
}

/** How to make this device trust the computer's own certificate authority, step by step. */
export function certificateSteps(platform: Platform): string[] {
  if (platform === "android")
    return [
      "On the computer, open Agent → Settings → Remote access and download the certificate authority (a .crt file) to this phone.",
      "Open Settings → Security and privacy → More security settings → Encryption and credentials → Install a certificate → CA certificate, and pick the file. The names differ a little between makers.",
      "Chrome and Samsung Internet trust it at once. Firefox needs Settings → About Firefox, tap the logo five times, then Secret settings → Use third party CA certificates.",
      "Open the HTTPS address again.",
    ];
  if (platform === "ios")
    return [
      "On the computer, open Agent → Settings → Remote access and open the certificate profile on this device in Safari.",
      "Open Settings → General → VPN and device management, pick the profile and install it.",
      "Open Settings → General → About → Certificate trust settings and turn on full trust for it.",
      "Open the HTTPS address again.",
    ];
  return [
    "Download the certificate authority from Agent → Settings → Remote access on the computer.",
    "Add it to this system's or browser's trusted authorities.",
    "Open the HTTPS address again.",
  ];
}

export type Probe = "trusted" | "unreachable";

/**
 * Whether this browser reaches `origin` over HTTPS. A response that scripts cannot read still means the certificate
 * was accepted; a failure is an untrusted certificate or a closed port, which the browser does not tell apart.
 */
export async function probeHttps(origin: string, fetchImpl: typeof fetch = fetch, timeout = 5000): Promise<Probe> {
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), timeout);
  try {
    await fetchImpl(`${origin}/client/v1/ping`, {
      mode: "no-cors",
      cache: "no-store",
      credentials: "omit",
      signal: abort.signal,
    });
    return "trusted";
  } catch {
    return "unreachable";
  } finally {
    clearTimeout(timer);
  }
}

/** The HTTPS address the computer may also serve on, for a page opened over plain HTTP: same host, its HTTPS port. */
export function httpsOriginFor(url: Pick<URL, "hostname">, port: string | null) {
  const host = url.hostname.includes(":") && !url.hostname.startsWith("[") ? `[${url.hostname}]` : url.hostname;
  return `https://${host}${port ? `:${port}` : ""}`;
}

/** A service worker that cannot register over HTTPS with a SecurityError means the certificate is not trusted. */
export function untrustedCertificate(error: unknown, protocol: string) {
  return protocol === "https:" && error instanceof Error && error.name === "SecurityError";
}
