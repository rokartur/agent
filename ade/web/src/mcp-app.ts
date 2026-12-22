// MCP Apps (the io.modelcontextprotocol/ui extension): an MCP tool's interactive HTML, shown under its call. The
// document and policy follow T3 Code's packages/shared/src/mcpApp.ts; ade/tauri/src/local_page serves the document
// from 127.0.0.1, an origin without IPC, with the sandbox and policy again as headers.

import type { Call } from "./thread";

export const MCP_APP_PROTOCOL_VERSION = "2026-01-26";
export const MCP_APP_MIME_TYPE = "text/html;profile=mcp-app";
export const MCP_APP_EXTENSION_ID = "io.modelcontextprotocol/ui";
export const MCP_APP_RESOURCE_SCHEME = "ui://";
/** The frame URL's query parameter with the window's color scheme, which the app paints with before it asks. */
export const MCP_APP_COLOR_SCHEME_PARAM = "ade-color-scheme";
export const MCP_APP_DOCUMENT_MESSAGE = "ade-mcp-app-document";
export const MCP_APP_DOCUMENT_TIMEOUT_MS = 5_000;

const MIN_HEIGHT = 80;
export const MCP_APP_DEFAULT_HEIGHT = 320;
export const MCP_APP_MAX_HEIGHT = 2000;
/** T3 Code's limit on an app's document. */
export const MCP_APP_MAX_HTML_BYTES = 5 * 1024 * 1024;
const MAX_DOMAINS = 32;
const MAX_DOMAIN_LENGTH = 256;

export type McpAppCsp = {
  connectDomains?: string[];
  resourceDomains?: string[];
  frameDomains?: string[];
  baseUriDomains?: string[];
};

/** A tool result as MCP sends it; the host drops what the MCP Apps SDK would reject. */
export type McpAppToolResult = {
  content: unknown[];
  structuredContent?: unknown;
  isError?: boolean;
  _meta?: unknown;
};

export type McpApp = {
  /** Stable while the call's row lives: the frame keeps its document across updates of the call. */
  key: string;
  uri: string;
  /** Empty while the page is a saved one, which `document` names. */
  html: string;
  document?: string;
  /** The call the app came with, when the agent can pass the app's requests on to its server. */
  call?: string;
  server: string;
  tool: string;
  csp?: McpAppCsp;
  prefersBorder?: boolean;
  input: unknown;
  /** Absent while the call runs, and for a saved page, whose file has it. */
  result?: McpAppToolResult;
};

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

// Scheme-qualified origins with an optional subdomain wildcard, so a declared domain cannot widen the policy.
const DOMAIN_PATTERN = /^(?:https?|wss?):\/\/(?:\*\.)?[a-z0-9-]+(?:\.[a-z0-9-]+)*(?::\d{1,5})?$/i;
// Names that reach this computer or its networks rather than the internet. An app must not reach them from the
// user's machine, whatever it declares.
const PRIVATE_SUFFIXES = [".localhost", ".local", ".internal", ".lan", ".home.arpa", ".ts.net", ".intranet"];

// ade/tauri/src/local_page/app_document.rs filters the origins again with the same rules for the header.
function isPublicOrigin(domain: string) {
  if (domain.length > MAX_DOMAIN_LENGTH || !DOMAIN_PATTERN.test(domain)) return false;
  const host = domain
    .replace(/^[a-z]+:\/\/(?:\*\.)?/i, "")
    .replace(/:\d+$/, "")
    .toLowerCase();
  const labels = host.split(".");
  // One label is a name on this network, or with a wildcard (`*.com`) every site under a top-level domain.
  if (labels.length < 2) return false;
  if (labels.every((label) => /^\d+$/.test(label))) return false;
  return !PRIVATE_SUFFIXES.some((suffix) => `.${host}`.endsWith(suffix));
}

function readDomains(value: unknown): string[] | undefined {
  if (!Array.isArray(value)) return undefined;
  const domains = value
    .filter((domain): domain is string => typeof domain === "string" && isPublicOrigin(domain))
    .slice(0, MAX_DOMAINS);
  return domains.length === 0 ? undefined : domains;
}

/** The origins an app declares in `_meta.ui.csp`, without any that would widen the policy or reach private hosts. */
export function readMcpAppCsp(value: unknown): McpAppCsp | undefined {
  if (!isObject(value)) return undefined;
  const csp: McpAppCsp = {};
  for (const key of ["connectDomains", "resourceDomains", "frameDomains", "baseUriDomains"] as const) {
    const domains = readDomains(value[key]);
    if (domains !== undefined) csp[key] = domains;
  }
  return Object.keys(csp).length === 0 ? undefined : csp;
}

/** Blocks every undeclared origin, the document's own included. */
export function mcpAppContentSecurityPolicy(csp: McpAppCsp | undefined): string {
  const resources = csp?.resourceDomains?.join(" ") ?? "";
  const list = (domains: string[] | undefined, fallback: string) =>
    domains === undefined || domains.length === 0 ? fallback : domains.join(" ");
  return [
    "default-src 'none'",
    `script-src 'unsafe-inline' ${resources}`.trim(),
    `style-src 'unsafe-inline' ${resources}`.trim(),
    `img-src data: blob: ${resources}`.trim(),
    `font-src data: ${resources}`.trim(),
    `media-src data: blob: ${resources}`.trim(),
    `connect-src ${list(csp?.connectDomains, "'none'")}`,
    // A blob: frame holds HTML the app already has, with its opaque origin, sandbox and policy.
    `frame-src blob: ${csp?.frameDomains?.join(" ") ?? ""}`.trim(),
    "object-src 'none'",
    `base-uri ${list(csp?.baseUriDomains, "'none'")}`,
    "form-action 'none'",
  ].join("; ");
}

const escapeAttribute = (value: string) => value.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;");

function injectCsp(html: string, csp: McpAppCsp | undefined) {
  const meta = `<meta http-equiv="Content-Security-Policy" content="${escapeAttribute(mcpAppContentSecurityPolicy(csp))}">`;
  // After the doctype, so the document stays in standards mode; the parser moves the tag into the head.
  const doctype = /^\uFEFF?\s*<!doctype[^>]*>/i.exec(html);
  return doctype ? `${doctype[0]}${meta}${html.slice(doctype[0].length)}` : `<!doctype html>${meta}${html}`;
}

const AFTER_POLICY = /^\uFEFF?\s*<!doctype[^>]*>\s*(?:<meta\s+http-equiv="Content-Security-Policy"[^>]*>)?/i;

function afterPolicy(html: string, script: string) {
  const prefix = AFTER_POLICY.exec(html);
  return prefix ? `${prefix[0]}${script}${html.slice(prefix[0].length)}` : `<!doctype html>${script}${html}`;
}

// The color scheme from the frame URL before `ui/initialize`, then from the host's answers. A meta tag, unlike an
// inline style, survives the app's own <html style>.
const THEME_BOOTSTRAP = `<script>
(() => {
  try {
    const initial = new URLSearchParams(location.search).get(${JSON.stringify(MCP_APP_COLOR_SCHEME_PARAM)});
    if (initial === "light" || initial === "dark") {
      const meta = document.createElement("meta");
      meta.name = "color-scheme";
      meta.content = initial;
      document.head.append(meta);
    }
  } catch {}
  window.addEventListener("message", (event) => {
    if (event.source !== window.parent) return;
    const message = event.data;
    if (!message || message.jsonrpc !== "2.0") return;
    const theme = message.method === "ui/notifications/host-context-changed"
      ? message.params?.theme
      : message.id !== undefined && message.method === undefined
        ? message.result?.hostContext?.theme
        : undefined;
    if (theme === "light" || theme === "dark") document.documentElement.style.colorScheme = theme;
  });
})();
</script>`;

// An opaque document throws on cookie reads; analytics code often expects an empty string.
const COOKIE_BOOTSTRAP = `<script>(function(){try{void document.cookie;}catch(error){if(error&&error.name==="SecurityError"){Object.defineProperty(document,"cookie",{configurable:true,get:function(){return "";},set:function(){}});}}})();</script>`;

// Binds the host's bridge to this document rather than to the frame's window, which outlives it: the document's
// first script hands the host a private port and the proof only the host knows, then removes itself. The host
// answers only over the port and acts on a message only once this document confirms it is still alive.
function documentBootstrap(proof: string) {
  return `<script>(function(){
var host=window.parent,channel=new MessageChannel(),port=channel.port1,live=true;
var post=port.postMessage.bind(port),close=port.close.bind(port);
var check=new Event("${MCP_APP_DOCUMENT_MESSAGE}-check"),confirmed=false;
var checkDocument=document.dispatchEvent.bind(document);
document.addEventListener(check.type,function(event){if(event===check)confirmed=true;},true);
document.currentScript.remove();
function stop(){if(!live)return;live=false;post({closed:true});close();}
window.addEventListener("pagehide",function(event){if(event.isTrusted)stop();},true);
window.addEventListener("keydown",function(event){
  if(live&&event.isTrusted&&!event.isComposing&&event.key==="Escape")post({escape:true});
},true);
port.onmessage=function(event){
  var data=event.data;
  if(!live||!data)return;
  confirmed=false;
  checkDocument(check);
  if(!confirmed){stop();return;}
  if("alive" in data)post({alive:data.alive});
  else{
    var relayed=new MessageEvent("message",{data:data.message,origin:data.origin});
    Object.defineProperty(relayed,"source",{value:host});
    window.dispatchEvent(relayed);
  }
};
host.postMessage({ade:${JSON.stringify(MCP_APP_DOCUMENT_MESSAGE)},proof:${JSON.stringify(proof).replace(/</g, "\\u003c")}},"*",[channel.port2]);
})();</script>`;
}

/** The document the preview server serves for an app: policy, then the bootstraps, then the app's own HTML. */
export function mcpAppDocument(html: string, csp: McpAppCsp | undefined, proof: string): string {
  let document = injectCsp(html, csp);
  document = afterPolicy(document, THEME_BOOTSTRAP);
  document = afterPolicy(document, COOKIE_BOOTSTRAP);
  return afterPolicy(document, documentBootstrap(proof));
}

export function clampMcpAppHeight(height: number): number {
  if (!Number.isFinite(height)) return MCP_APP_DEFAULT_HEIGHT;
  return Math.round(Math.min(MCP_APP_MAX_HEIGHT, Math.max(MIN_HEIGHT, height)));
}

/** An app's resource: the MCP Apps profile, or a `ui://` address that older servers send as plain HTML. */
export function isMcpAppResource(resource: { mimeType?: unknown; uri?: unknown }): boolean {
  const mime = typeof resource.mimeType === "string" ? resource.mimeType.toLowerCase().replace(/\s+/g, "") : "";
  if (!mime.startsWith("text/html")) return false;
  return mime.includes("profile=mcp-app") || (typeof resource.uri === "string" && resource.uri.startsWith("ui://"));
}

/** The server and tool of a call's title: Claude Code names MCP tools `mcp__<server>__<tool>`. */
export function mcpToolNames(title: string): { server: string; tool: string } {
  const named = /^mcp__(.+?)__([^\s]+)/.exec(title);
  if (named) return { server: named[1]!, tool: named[2]! };
  const name = title.trim().slice(0, 80) || "app";
  return { server: name, tool: name };
}

function resourceText(resource: Record<string, unknown>): string | undefined {
  if (typeof resource.text === "string") return resource.text;
  if (typeof resource.blob !== "string") return undefined;
  try {
    return new TextDecoder().decode(Uint8Array.from(atob(resource.blob), (char) => char.charCodeAt(0)));
  } catch {
    return undefined;
  }
}

/** What Agent's Codex adapter says of an app beside its block, where no MCP server can write. */
function appOf(item: unknown) {
  const app = isObject(item) && isObject(item.app) ? item.app : undefined;
  if (typeof app?.server !== "string" || typeof app.tool !== "string") return undefined;
  return {
    server: app.server,
    tool: app.tool,
    ...(typeof app.document === "string" ? { document: app.document } : {}),
    ...(isObject(app.result) ? { result: app.result as McpAppToolResult } : {}),
  };
}

const resourceOf = (item: unknown): Record<string, unknown> | undefined => {
  const block = isObject(item) && isObject(item.content) ? item.content : item;
  return isObject(block) && block.type === "resource" && isObject(block.resource) ? block.resource : undefined;
};

function resultOf(call: Pick<Call, "status" | "content" | "output">): McpAppToolResult | undefined {
  if (call.status !== "completed" && call.status !== "failed") return undefined;
  const failed = call.status === "failed" ? { isError: true } : {};
  const output = call.output;
  if (isObject(output) && Array.isArray(output.content)) return output as McpAppToolResult;
  if (typeof output === "string") return { content: [{ type: "text", text: output }], ...failed };
  const texts = call.content.flatMap((item) => {
    const block = isObject(item) && isObject(item.content) ? item.content : item;
    return isObject(block) && block.type === "text" && typeof block.text === "string"
      ? [{ type: "text", text: block.text }]
      : [];
  });
  return { content: texts, ...failed };
}

/** The apps a tool call returned, with the call's input and, once it ends, its result. */
export function mcpAppsOfCall(call: Call): McpApp[] {
  const names = mcpToolNames(call.title);
  const apps: McpApp[] = [];
  for (const item of call.content) {
    const resource = resourceOf(item);
    if (!resource || !isMcpAppResource(resource)) continue;
    const { result, ...from } = appOf(item) ?? {};
    const html = "document" in from ? "" : resourceText(resource);
    const uri = typeof resource.uri === "string" ? resource.uri : "";
    if (html === undefined) continue;
    const ui = isObject(resource._meta) && isObject(resource._meta.ui) ? resource._meta.ui : {};
    const csp = readMcpAppCsp(ui.csp);
    apps.push({
      key: `${call.id}:${uri}`,
      uri,
      html,
      ...names,
      ...from,
      ...("server" in from ? { call: call.id } : {}),
      ...(csp ? { csp } : {}),
      ...(typeof ui.prefersBorder === "boolean" ? { prefersBorder: ui.prefersBorder } : {}),
      input: call.input,
      // A saved page's file has the whole result; the call's own may be cut.
      result: result ?? ("document" in from ? undefined : resultOf(call)),
    });
  }
  return apps;
}

/** An app the agent sent in a message rather than under a call: it has no input or result. */
export function mcpAppOfHtml(uri: string, html: string): McpApp | null {
  if (!uri.startsWith(MCP_APP_RESOURCE_SCHEME)) return null;
  const server = uri.slice(MCP_APP_RESOURCE_SCHEME.length).split(/[/?#]/, 1)[0] || "app";
  return { key: uri, uri, html, server, tool: server, input: {} };
}

/** ADE's theme as the MCP Apps standard variables, from the values of its own. */
export function mcpAppStyleVariables(theme: Readonly<Record<string, string>>): Record<string, string> {
  const pairs: [string, string][] = [
    ["--color-background-primary", "--background"],
    ["--color-background-secondary", "--surface"],
    ["--color-background-tertiary", "--surface-muted"],
    ["--color-background-inverse", "--foreground"],
    ["--color-text-primary", "--foreground"],
    ["--color-text-secondary", "--text-secondary"],
    ["--color-text-tertiary", "--text-muted"],
    ["--color-text-inverse", "--background"],
    ["--color-text-info", "--info"],
    ["--color-text-danger", "--danger"],
    ["--color-text-success", "--success"],
    ["--color-text-warning", "--warning"],
    ["--color-border-primary", "--border"],
    ["--color-border-secondary", "--border-subtle"],
    ["--color-border-danger", "--danger"],
    ["--color-ring-primary", "--accent"],
    ["--font-sans", "--font-sans"],
    ["--font-mono", "--font-mono"],
    ["--border-radius-md", "--radius-md"],
  ];
  const variables: Record<string, string> = {};
  for (const [name, source] of pairs) {
    const value = theme[source]?.trim();
    if (value) variables[name] = value;
  }
  return variables;
}

/** The theme variables `mcpAppStyleVariables` reads, from the window's computed style. */
export const MCP_APP_THEME_SOURCES = [
  "--background",
  "--surface",
  "--surface-muted",
  "--foreground",
  "--text-secondary",
  "--text-muted",
  "--info",
  "--danger",
  "--success",
  "--warning",
  "--border",
  "--border-subtle",
  "--accent",
  "--font-sans",
  "--font-mono",
  "--radius-md",
];
