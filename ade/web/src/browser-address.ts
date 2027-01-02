// What the browser tab's address bar opens. The web rules are T3 Code's resolveAddressBarInput
// (packages/shared/src/preview.ts), so both address bars read the same text the same way; ADE adds files on this
// computer, which the preview server in ade/host/src/local_page.rs shows.

import { translate } from "./internationalization";
import { isWindowsDrivePath } from "./project-sources-model";

/** A web page, or a file on this computer: an absolute path (`/…` or `C:\…`), `~/` for the home folder, or a `file:` URL. */
export type Address = { kind: "web"; url: string } | { kind: "file"; path: string };

export type SearchEngine = "duckduckgo" | "google" | "bing" | "brave" | "kagi" | "ecosia" | "custom";

/** The search engines of T3 Code's `browserSearchEngine`; `%s` is where the query goes. */
export const SEARCH_ENGINES: Record<Exclude<SearchEngine, "custom">, { label: string; template: string }> = {
  duckduckgo: { label: "DuckDuckGo", template: "https://duckduckgo.com/?q=%s" },
  google: { label: "Google", template: "https://www.google.com/search?q=%s" },
  bing: { label: "Bing", template: "https://www.bing.com/search?q=%s" },
  brave: { label: "Brave Search", template: "https://search.brave.com/search?q=%s" },
  kagi: { label: "Kagi", template: "https://kagi.com/search?q=%s" },
  ecosia: { label: "Ecosia", template: "https://www.ecosia.org/search?q=%s" },
};

const DEFAULT_TEMPLATE = SEARCH_ENGINES.duckduckgo.template;

type Reason = "empty" | "parse" | "unsupported-protocol";

/** An address the tab cannot open. The message never repeats the input, which may hold credentials or tokens. */
export class AddressError extends Error {
  readonly reason: Reason;
  readonly protocol: string | undefined;
  readonly inputLength: number;

  constructor(reason: Reason, inputLength: number, protocol?: string) {
    super(
      reason === "empty"
        ? translate("Type an address or a search.")
        : reason === "parse"
          ? translate("This is not a web address.")
          : translate("The browser opens http and https pages and files on this computer, not {protocol} links.", {
              protocol: protocol!,
            }),
    );
    this.name = "AddressError";
    this.reason = reason;
    this.protocol = protocol;
    this.inputLength = inputLength;
  }
}

const LOCALHOST_NAME = String.raw`(?:[a-z\d](?:[a-z\d-]*[a-z\d])?\.)*localhost\.?`;
const LOCALHOST_NAME_PATTERN = new RegExp(`^${LOCALHOST_NAME}$`, "i");
const ADDRESS_HOST_PATTERN = new RegExp(
  String.raw`^(?:${LOCALHOST_NAME}|\d{1,3}(?:\.\d{1,3}){3}|\[[\da-f:.]+\])$`,
  "i",
);
const LOOPBACK_PREFIX_PATTERN = /^(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\])(?::|\/|$)/i;
const BARE_HOST_PORT_PATTERN = /^[^/?#:@]+:\d+(?:[/?#]|$)/;
const URL_SCHEME_WITH_AUTHORITY_PATTERN = /^(?:[a-z][a-z\d+.-]*:\/\/|https?:\/)/i;
const PROTOCOL_RELATIVE_AUTHORITY_PATTERN = /^\/\/[^/?#\\\s]/;
const KNOWN_NON_WEB_SCHEMES: ReadonlySet<string> = new Set([
  "about:",
  "blob:",
  "chrome:",
  "data:",
  "file:",
  "ftp:",
  "javascript:",
  "mailto:",
  "sms:",
  "ssh:",
  "tel:",
  "view-source:",
  "ws:",
  "wss:",
]);

const protocolOf = (raw: string) => /^([A-Za-z][A-Za-z\d+.-]*):/.exec(raw)?.[1]?.toLowerCase().concat(":");

const fill = (template: string, query: string) => template.replaceAll("%s", encodeURIComponent(query));

/** A custom search URL: http(s) with `%s` where the query goes, never in the host or the credentials. */
export function isValidSearchTemplate(template: string): boolean {
  if (!template.includes("%s")) return false;
  try {
    const authority = (url: URL) => `${url.username}:${url.password}@${url.host}`;
    const url = new URL(fill(template, "a"));
    const other = new URL(fill(template, "b"));
    return (url.protocol === "http:" || url.protocol === "https:") && authority(url) === authority(other);
  } catch {
    return false;
  }
}

/** The search URL for the engine; an unusable custom one falls back to DuckDuckGo so a query always searches. */
export function searchTemplate(engine: SearchEngine, custom: string): string {
  if (engine !== "custom") return SEARCH_ENGINES[engine].template;
  const trimmed = custom.trim();
  return isValidSearchTemplate(trimmed) ? trimmed : DEFAULT_TEMPLATE;
}

const isLoopbackName = (host: string) => {
  const name = host
    .toLowerCase()
    .replace(/^\[|\]$/g, "")
    .replace(/\.+$/u, "");
  if (name === "localhost" || name === "::1" || name.endsWith(".localhost")) return true;
  if (name === "0.0.0.0" || name === "::") return true;
  const parts = name.split(".").map(Number);
  return parts.length === 4 && parts.every((part) => Number.isInteger(part) && part >= 0 && part <= 255)
    ? parts[0] === 127
    : false;
};

/** An http(s) URL from what was typed, with http for loopback names and https for the rest. */
export function normalizeWebUrl(raw: string): string {
  const trimmed = raw.trim();
  if (trimmed.length === 0) throw new AddressError("empty", raw.length);
  const explicit = protocolOf(trimmed);
  if (explicit !== undefined && KNOWN_NON_WEB_SCHEMES.has(explicit))
    throw new AddressError("unsupported-protocol", raw.length, explicit);
  const useHttp = LOOPBACK_PREFIX_PATTERN.test(trimmed);
  const hasScheme =
    URL_SCHEME_WITH_AUTHORITY_PATTERN.test(trimmed) ||
    ((explicit === "http:" || explicit === "https:") && !BARE_HOST_PORT_PATTERN.test(trimmed));
  const candidate = hasScheme ? trimmed : `${useHttp ? "http" : "https"}://${trimmed}`;
  let parsed: URL;
  try {
    parsed = new URL(candidate);
  } catch {
    throw new AddressError("parse", raw.length, protocolOf(candidate));
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:")
    throw new AddressError("unsupported-protocol", raw.length, parsed.protocol);
  // RFC 6761 keeps every *.localhost name on loopback; re-parse so an explicit :443 stays a port of http.
  if (!hasScheme && !useHttp && isLoopbackName(parsed.hostname)) return new URL(`http://${trimmed}`).href;
  return parsed.href;
}

function fileAddress(trimmed: string, inputLength: number): Address | undefined {
  if (/^~[/\\]/.test(trimmed) || isWindowsDrivePath(trimmed) || (trimmed.startsWith("/") && !trimmed.startsWith("//")))
    return { kind: "file", path: trimmed };
  if (protocolOf(trimmed) !== "file:") return undefined;
  let url: URL;
  try {
    url = new URL(trimmed);
  } catch {
    throw new AddressError("parse", inputLength, "file:");
  }
  // A file URL with a host names another computer's share.
  if (url.hostname !== "" && url.hostname !== "localhost")
    throw new AddressError("unsupported-protocol", inputLength, "file:");
  let path: string;
  try {
    path = decodeURIComponent(url.pathname);
  } catch {
    throw new AddressError("parse", inputLength, "file:");
  }
  // `file:///C:/site/a.html` names `C:/site/a.html`.
  return { kind: "file", path: isWindowsDrivePath(path.slice(1)) ? path.slice(1) : path };
}

/** What the address bar opens for `input`: a page, a file, or a search with `template`. */
export function resolveAddress(input: string, template: string = DEFAULT_TEMPLATE): Address {
  const trimmed = input.trim();
  if (trimmed.length === 0) throw new AddressError("empty", input.length);
  const file = fileAddress(trimmed, input.length);
  if (file) return file;
  const web = (url: string): Address => ({ kind: "web", url });
  if (URL_SCHEME_WITH_AUTHORITY_PATTERN.test(trimmed)) return web(normalizeWebUrl(trimmed));
  const address = PROTOCOL_RELATIVE_AUTHORITY_PATTERN.test(trimmed) ? trimmed.slice(2) : trimmed;
  if (/\s/.test(address)) {
    // Text with spaces is a search unless it starts with a localhost name, or an IP address and a port, then a
    // path, query or fragment: "10.0.0.0/8 vs 172.16.0.0/12" and "16:9/4:3 ratio" are text.
    const [, host, port] = /^([^/?#:@]+|\[[^/?#@]+\])(:\d+)?[/?#]/.exec(address) ?? [];
    const pattern = port === undefined ? LOCALHOST_NAME_PATTERN : ADDRESS_HOST_PATTERN;
    if (host !== undefined && pattern.test(host)) {
      try {
        return web(normalizeWebUrl(trimmed));
      } catch {
        // Not an address after all: search for it.
      }
    }
  } else {
    // An explicit scheme is refused before URL parsing reads mailto as the credentials of a bare host.
    const protocol = protocolOf(trimmed);
    if (protocol !== undefined && (KNOWN_NON_WEB_SCHEMES.has(protocol) || !BARE_HOST_PORT_PATTERN.test(trimmed))) {
      if (protocol === "http:" || protocol === "https:") return web(normalizeWebUrl(trimmed));
      if (KNOWN_NON_WEB_SCHEMES.has(protocol)) throw new AddressError("unsupported-protocol", input.length, protocol);
      // An unknown prefix such as "std::vector" or "re:invent" is text, not a scheme.
      return web(fill(template, trimmed));
    }
    const authority = address.split(/[/?#]/, 1)[0] ?? "";
    const host = authority.replace(/^[^@]*@/, "").replace(/:\d+$/, "");
    const hasPort = host.length < authority.replace(/^[^@]*@/, "").length;
    if (hasPort || ADDRESS_HOST_PATTERN.test(host) || /^[^.]+(?:\.[^.]+)+\.?$/.test(host)) {
      try {
        return web(normalizeWebUrl(trimmed));
      } catch {
        // Not an address after all: search for it.
      }
    }
  }
  return web(fill(template, trimmed));
}

/** The address bar's text for an address: a file by its `file:` URL. */
export function shownAddress(address: Address): string {
  if (address.kind === "web") return address.url;
  const { path } = address;
  const encoded = (names: string[]) => names.map(encodeURIComponent).join("/");
  if (!isWindowsDrivePath(path)) return `file://${encoded(path.split("/"))}`;
  return `file:///${path.slice(0, 2)}${encoded(path.slice(2).split(/[/\\]/))}`;
}
