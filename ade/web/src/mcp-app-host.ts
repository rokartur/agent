// The host side of an MCP App's JSON-RPC bridge, after T3 Code's packages/client-runtime/src/mcpApps/host.ts. An app
// can show its call's input and result, send the user's text to the thread, open a link, save files and go full
// screen, each only as the frame decides (a click in the app, the user's confirmation). ADE is not the MCP client of
// the agent's servers: the server's tools, its resources and the model's context are there only when the agent
// passes the app's requests on (`McpAppServer`).

import { MCP_APP_PROTOCOL_VERSION, type McpAppCsp, type McpAppToolResult } from "./mcp-app";

const MAX_MESSAGE_BYTES = 256 * 1024;
const MAX_PENDING_REQUESTS = 16;
const TEARDOWN_TIMEOUT_MS = 2000;
const encoder = new TextEncoder();

type JsonRpcId = string | number;

export type McpAppDisplayMode = "inline" | "fullscreen" | "pip";

export type McpAppHostContext = {
  theme: "light" | "dark";
  styles: { variables: Record<string, string> };
  displayMode: McpAppDisplayMode;
  availableDisplayModes: McpAppDisplayMode[];
  /** `maxHeight` while the frame follows the app's height, `height` while the app must fit a fixed box. */
  containerDimensions: { width: number; maxHeight: number } | { width: number; height: number };
  platform: "web" | "desktop" | "mobile";
  locale?: string;
  timeZone?: string;
  userAgent?: string;
  deviceCapabilities?: { touch?: boolean; hover?: boolean };
  safeAreaInsets?: { top: number; right: number; bottom: number; left: number };
  /** The tool whose call the app came with, as its server lists it. */
  toolInfo?: { tool: unknown };
};

/** A file the app asks to save: its bytes, or the address its server reads it from. */
export type McpAppDownload = { name: string; mimeType?: string } & ({ bytes: Uint8Array } | { uri: string });

/** The app's own MCP server, reached through the agent. */
export type McpAppServer = {
  callTool: (name: string, args: Record<string, unknown>) => Promise<McpAppToolResult>;
  readResource: (uri: string) => Promise<unknown>;
  /** Replaces what the app tells the agent with the next message; empty text takes it back. */
  updateModelContext: (text: string) => Promise<void>;
};

/** A request the host turned down; its message goes to the app as the JSON-RPC error. */
export class McpAppRefusal extends Error {
  constructor(message: string) {
    super(message);
    this.name = "McpAppRefusal";
  }
}

export type McpAppHostOptions = {
  /** The origins the app declared, already filtered, which it may read back from the initialize answer. */
  csp: McpAppCsp | undefined;
  hostVersion: string;
  post: (message: unknown) => void;
  hostContext: () => McpAppHostContext;
  openLink: (url: string) => Promise<void>;
  sendMessage: (text: string) => Promise<void>;
  requestDisplayMode: (mode: McpAppDisplayMode) => Promise<McpAppDisplayMode>;
  downloadFile: (files: McpAppDownload[]) => Promise<void>;
  /** Absent when the agent cannot pass the app's requests on. */
  server?: McpAppServer;
  onRequestTeardown: () => void;
  onSizeChanged: (size: { width?: number; height?: number }) => void;
};

export type McpAppHost = {
  /** One message the app posted; the caller has already checked that it came from the app's document. */
  receive: (data: unknown) => void;
  setToolCall: (call: { arguments: unknown; result: McpAppToolResult | undefined }) => void;
  updateHostContext: () => void;
  /** Asks the app to wrap up (`ui/resource-teardown`), then disposes the host once it answers or after 2 s. */
  teardown: () => Promise<void>;
  dispose: () => void;
};

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const isId = (value: unknown): value is JsonRpcId =>
  typeof value === "string" || (typeof value === "number" && Number.isFinite(value));

function stringifyJson(value: unknown): string | undefined {
  try {
    return JSON.stringify(value);
  } catch {
    return undefined;
  }
}

const CONTENT_BLOCK_FIELDS: ReadonlyMap<string, string[]> = new Map([
  ["text", ["text"]],
  ["image", ["data", "mimeType"]],
  ["audio", ["data", "mimeType"]],
  ["resource_link", ["uri", "name"]],
]);

function isContentBlock(block: unknown): boolean {
  if (!isObject(block) || typeof block.type !== "string") return false;
  if (block.type === "resource") {
    const resource = block.resource;
    return (
      isObject(resource) &&
      typeof resource.uri === "string" &&
      (typeof resource.text === "string" || typeof resource.blob === "string")
    );
  }
  const fields = CONTENT_BLOCK_FIELDS.get(block.type);
  return fields !== undefined && fields.every((field) => typeof block[field] === "string");
}

// The MCP Apps SDK rejects a whole notification over one field it does not accept: null for an absent field (Codex
// sends `_meta: null`), or a block MCP does not define, such as an image whose bytes were stripped.
function normalizeResult(result: McpAppToolResult): McpAppToolResult {
  return {
    content: Array.isArray(result.content) ? result.content.filter(isContentBlock) : [],
    ...(isObject(result.structuredContent) ? { structuredContent: result.structuredContent } : {}),
    ...(result.isError === true ? { isError: true } : {}),
    ...(isObject(result._meta) ? { _meta: result._meta } : {}),
  };
}

const errorMessage = (error: unknown) =>
  error instanceof McpAppRefusal
    ? error.message
    : error instanceof Error && error.message.trim() !== ""
      ? error.message
      : "Request failed.";

/** What ADE leaves to the agent's MCP client, which the app would otherwise reach through the host. */
const NEEDS_SERVER = new Set(["tools/call", "resources/read", "ui/update-model-context"]);

const MAX_DOWNLOAD_NAME = 120;

/** The bytes of an MCP resource's text or base64 contents. */
export function mcpResourceBytes(content: unknown): Uint8Array | undefined {
  if (!isObject(content)) return undefined;
  if (typeof content.text === "string") return encoder.encode(content.text);
  if (typeof content.blob !== "string") return undefined;
  try {
    return Uint8Array.from(atob(content.blob), (char) => char.charCodeAt(0));
  } catch {
    return undefined;
  }
}

/** A name the user's file system takes, from the file's own or the end of its address. */
function downloadName(uri: unknown, name: unknown): string {
  const last = typeof uri === "string" ? uri.split(/[?#]/, 1)[0]!.split("/").findLast(Boolean) : undefined;
  const raw = typeof name === "string" && name.trim() !== "" ? name : (last ?? "download");
  const safe = Array.from(raw, (char) => (/[\\/:*?"<>|]/.test(char) || char.charCodeAt(0) < 32 ? "-" : char));
  return safe.join("").slice(0, MAX_DOWNLOAD_NAME) || "download";
}

function readDownloads(contents: unknown): McpAppDownload[] | undefined {
  if (!Array.isArray(contents) || contents.length === 0) return undefined;
  const files: McpAppDownload[] = [];
  for (const entry of contents as unknown[]) {
    const source = isObject(entry) && entry.type === "resource" ? entry.resource : entry;
    if (!isObject(entry) || !isObject(source)) return undefined;
    const file = {
      name: downloadName(source.uri, source.name),
      ...(typeof source.mimeType === "string" ? { mimeType: source.mimeType } : {}),
    };
    if (entry.type === "resource") {
      const bytes = mcpResourceBytes(source);
      if (bytes === undefined) return undefined;
      files.push({ ...file, bytes });
    } else if (entry.type === "resource_link" && typeof entry.uri === "string") files.push({ ...file, uri: entry.uri });
    else return undefined;
  }
  return files;
}

export function makeMcpAppHost(options: McpAppHostOptions): McpAppHost {
  let initialized = false;
  let disposed = false;
  let toolCall: { arguments: unknown; result: McpAppToolResult | undefined } | undefined;
  let toolCallSent = false;
  let pending = 0;
  let sentContext: McpAppHostContext | undefined;
  let appDisplayModes: string[] | undefined;
  let nextHostRequest = 0;
  const hostRequests = new Map<string, () => void>();

  const post = (message: unknown) => {
    if (!disposed) options.post(message);
  };
  const notify = (method: string, params: unknown) => post({ jsonrpc: "2.0", method, params });
  const respond = (id: JsonRpcId, result: unknown) => post({ jsonrpc: "2.0", id, result });
  const fail = (id: JsonRpcId, code: number, message: string) => post({ jsonrpc: "2.0", id, error: { code, message } });

  const sendToolCall = () => {
    if (!initialized || toolCall === undefined || toolCallSent) return;
    toolCallSent = true;
    notify("ui/notifications/tool-input", { arguments: isObject(toolCall.arguments) ? toolCall.arguments : {} });
    if (toolCall.result !== undefined) notify("ui/notifications/tool-result", normalizeResult(toolCall.result));
  };

  const answer = (id: JsonRpcId, run: () => Promise<unknown>) => {
    if (pending >= MAX_PENDING_REQUESTS) {
      fail(id, -32000, "Too many requests in flight.");
      return;
    }
    pending += 1;
    void run().then(
      (result) => {
        pending -= 1;
        respond(id, result);
      },
      (error: unknown) => {
        pending -= 1;
        fail(id, -32000, errorMessage(error));
      },
    );
  };

  /** A request only the app's server can answer. */
  const handleServerRequest = (
    server: McpAppServer,
    id: JsonRpcId,
    method: string,
    params: Record<string, unknown>,
  ) => {
    if (method === "tools/call") {
      const { name, arguments: args = {} } = params;
      if (typeof name !== "string" || name.trim() === "" || !isObject(args))
        return fail(id, -32602, "tools/call needs a tool name and object arguments.");
      return answer(id, () => server.callTool(name, args).then(normalizeResult));
    }
    if (method === "resources/read") {
      const { uri } = params;
      if (typeof uri !== "string" || uri.trim() === "") return fail(id, -32602, "resources/read needs a uri.");
      return answer(id, () => server.readResource(uri));
    }
    const { content = [], structuredContent: structured } = params;
    if (!Array.isArray(content) || (structured !== undefined && !isObject(structured)))
      return fail(id, -32602, "Model context needs content blocks or an object of structured content.");
    const texts = content.map((block: unknown) => (isObject(block) && block.type === "text" ? block.text : undefined));
    if (texts.some((text) => typeof text !== "string"))
      return fail(id, -32602, "Only text and structured content are supported.");
    if (structured !== undefined) texts.push(JSON.stringify(structured));
    return answer(id, () => server.updateModelContext(texts.join("\n")).then(() => ({})));
  };

  const handleRequest = (id: JsonRpcId, method: string, params: Record<string, unknown>) => {
    switch (method) {
      case "ui/initialize": {
        const declared = isObject(params.appCapabilities) ? params.appCapabilities.availableDisplayModes : undefined;
        appDisplayModes = Array.isArray(declared)
          ? declared.filter((mode): mode is string => typeof mode === "string")
          : undefined;
        sentContext = options.hostContext();
        respond(id, {
          protocolVersion: MCP_APP_PROTOCOL_VERSION,
          hostInfo: { name: "ade", version: options.hostVersion },
          hostCapabilities: {
            openLinks: {},
            logging: {},
            message: { text: {} },
            downloadFile: {},
            ...(options.server
              ? {
                  serverTools: {},
                  serverResources: {},
                  updateModelContext: { text: {}, structuredContent: {} },
                }
              : {}),
            // No permissions: the frame's sandbox grants none, whatever the app asks for.
            sandbox: options.csp === undefined ? {} : { csp: options.csp },
          },
          hostContext: sentContext,
        });
        return;
      }
      case "ping":
        respond(id, {});
        return;
      case "ui/open-link": {
        const url = params.url;
        if (typeof url !== "string" || !/^https?:\/\//i.test(url)) {
          fail(id, -32602, "Only http(s) links can be opened.");
          return;
        }
        answer(id, () => options.openLink(url).then(() => ({})));
        return;
      }
      case "ui/message": {
        // The SDK sends an array of content blocks; the spec's text shows one block.
        const blocks = Array.isArray(params.content) ? params.content : [params.content];
        const texts = blocks.map((block) =>
          isObject(block) && block.type === "text" && typeof block.text === "string" ? block.text : undefined,
        );
        if (params.role !== "user" || texts.length === 0 || texts.includes(undefined)) {
          fail(id, -32602, "Only text messages from the user role are supported.");
          return;
        }
        const text = texts.join("\n").trim();
        if (text === "") {
          fail(id, -32602, "ui/message needs non-empty text.");
          return;
        }
        answer(id, () => options.sendMessage(text).then(() => ({})));
        return;
      }
      case "ui/request-display-mode": {
        const current = options.hostContext().displayMode;
        const mode = params.mode;
        // A mode the host lacks, or the app did not declare, keeps the current one, which the answer names.
        const allowed =
          typeof mode === "string" &&
          options.hostContext().availableDisplayModes.includes(mode as McpAppDisplayMode) &&
          (appDisplayModes === undefined || appDisplayModes.includes(mode));
        if (!allowed || mode === current) {
          respond(id, { mode: current });
          return;
        }
        answer(id, () => options.requestDisplayMode(mode as McpAppDisplayMode).then((result) => ({ mode: result })));
        return;
      }
      case "ui/download-file": {
        const files = readDownloads(params.contents);
        if (files === undefined) {
          fail(id, -32602, "ui/download-file needs embedded resources or resource links.");
          return;
        }
        answer(id, () =>
          options.downloadFile(files).then(
            () => ({}),
            (error: unknown) => (error instanceof McpAppRefusal ? { isError: true } : Promise.reject(error)),
          ),
        );
        return;
      }
      default:
        if (!NEEDS_SERVER.has(method)) fail(id, -32601, `Method not found: ${method}`);
        else if (options.server) handleServerRequest(options.server, id, method, params);
        else fail(id, -32601, `${method} is not available: this agent does not connect apps to their MCP server.`);
    }
  };

  const handleNotification = (method: string, params: Record<string, unknown>) => {
    switch (method) {
      case "ui/notifications/initialized":
        if (initialized) return;
        initialized = true;
        sendToolCall();
        host.updateHostContext();
        return;
      case "ui/notifications/size-changed": {
        const width = typeof params.width === "number" ? params.width : undefined;
        const height = typeof params.height === "number" ? params.height : undefined;
        if (width !== undefined || height !== undefined)
          options.onSizeChanged({
            ...(width === undefined ? {} : { width }),
            ...(height === undefined ? {} : { height }),
          });
        return;
      }
      case "ui/notifications/request-teardown":
        options.onRequestTeardown();
        return;
      default:
    }
  };

  const handleResponse = (id: JsonRpcId) => {
    const settle = hostRequests.get(String(id));
    if (settle === undefined) return;
    hostRequests.delete(String(id));
    settle();
  };

  const host: McpAppHost = {
    receive: (data) => {
      if (disposed || !isObject(data) || data.jsonrpc !== "2.0") return;
      const requestId = isId(data.id) && typeof data.method === "string" ? data.id : undefined;
      const json = stringifyJson(data);
      if (json === undefined) {
        if (requestId !== undefined) fail(requestId, -32602, "Params must be JSON.");
        return;
      }
      if (encoder.encode(json).byteLength > MAX_MESSAGE_BYTES) {
        if (requestId !== undefined) fail(requestId, -32600, "Message too large.");
        return;
      }
      const method = data.method;
      if (typeof method !== "string") {
        if (isId(data.id) && ("result" in data || "error" in data)) handleResponse(data.id);
        return;
      }
      // postMessage keeps undefined, which JSON drops; act on the JSON form.
      const { params: jsonParams } = JSON.parse(json) as { params?: unknown };
      const params = isObject(jsonParams) ? jsonParams : {};
      if (isId(data.id)) handleRequest(data.id, method, params);
      else handleNotification(method, params);
    },
    setToolCall: (call) => {
      // A running call has no result yet; only its completion may replace it.
      if (toolCall === undefined || !toolCallSent) {
        if (toolCall?.result === undefined) toolCall = call;
        sendToolCall();
        return;
      }
      if (toolCall.result !== undefined || call.result === undefined) return;
      // The app already has this call's input; it only needs the result.
      toolCall = { arguments: toolCall.arguments, result: call.result };
      notify("ui/notifications/tool-result", normalizeResult(call.result));
    },
    updateHostContext: () => {
      // No messages before the app finishes initializing; it read the context from the initialize answer.
      if (!initialized || sentContext === undefined) return;
      const next = options.hostContext();
      const changes: Record<string, unknown> = {};
      for (const key of Object.keys(next) as (keyof McpAppHostContext)[]) {
        if (JSON.stringify(next[key]) !== JSON.stringify(sentContext[key])) changes[key] = next[key];
      }
      sentContext = next;
      if (Object.keys(changes).length > 0) notify("ui/notifications/host-context-changed", changes);
    },
    teardown: () =>
      new Promise<void>((resolve) => {
        let timer: ReturnType<typeof setTimeout> | undefined;
        const finish = () => {
          clearTimeout(timer);
          disposed = true;
          resolve();
        };
        // Before initialization the app has nothing to save and may not listen yet.
        if (disposed || !initialized) {
          finish();
          return;
        }
        const id = `ade-host-${nextHostRequest++}`;
        hostRequests.set(id, finish);
        timer = setTimeout(() => {
          hostRequests.delete(id);
          finish();
        }, TEARDOWN_TIMEOUT_MS);
        post({ jsonrpc: "2.0", id, method: "ui/resource-teardown", params: {} });
      }),
    dispose: () => {
      disposed = true;
      for (const finish of hostRequests.values()) finish();
      hostRequests.clear();
    },
  };
  return host;
}
