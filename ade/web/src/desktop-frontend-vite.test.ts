// WIN-14: the development server proves which checkout it is. The app's half is ade/tauri/src/desktop/frontend.rs; this
// drives the server's half over a real loopback socket, with a stand-in for Vite's own response.
import * as crypto from "node:crypto";
import * as fs from "node:fs";
import * as http from "node:http";
import type { AddressInfo } from "node:net";
import * as os from "node:os";
import * as path from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import {
  desktopFrontend,
  desktopFrontendMiddleware,
  FRONTEND_HEADER,
  FRONTEND_KEY,
  FRONTEND_PROOF,
  FRONTEND_WATCH_PATH,
  frontendFingerprint,
  frontendProof,
  worktreeKey,
} from "./desktop-frontend-vite";

const CHALLENGE = "0123456789abcdef0123456789abcdef";
const closers: (() => void)[] = [];
afterEach(() => {
  for (const close of closers.splice(0)) close();
});

function temp(name: string) {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), `agent-frontend-${name}-`));
  closers.push(() => fs.rmSync(directory, { recursive: true, force: true }));
  return directory;
}

/** What Vite would answer, in the three ways its middlewares write a response. */
function vite(req: http.IncomingMessage, res: http.ServerResponse) {
  if (req.url === "/src/main.tsx") {
    res.setHeader("Content-Type", "text/javascript");
    return res.end("export const answer = 42;\n");
  }
  if (req.url === "/logo.svg") {
    res.writeHead(200, { "Content-Type": "image/svg+xml", "Content-Length": 11 });
    res.write("<svg>");
    res.write(Buffer.from("</svg>"));
    return res.end();
  }
  res.writeHead(404, "Not Found", ["Content-Type", "text/plain"]);
  res.end("missing");
}

async function server(root = temp("root"), keys = temp("keys"), instance = "instance-1") {
  const logged: string[] = [];
  const middleware = desktopFrontendMiddleware({
    root,
    keyDirectory: keys,
    log: (line) => logged.push(line),
    instance,
  });
  const listening = http.createServer((req, res) => middleware(req, res, () => vite(req, res)));
  await new Promise<void>((resolve) => listening.listen(0, "127.0.0.1", resolve));
  closers.push(() => {
    listening.closeAllConnections();
    listening.close();
  });
  const origin = `http://127.0.0.1:${(listening.address() as AddressInfo).port}`;
  return { origin, logged, root, keys };
}

/** The key a watch response carries, checked as the app checks it. */
function verified(headers: Headers, challenge: string, more?: [string, number, string, string]) {
  const instance = headers.get(FRONTEND_HEADER)!;
  const signature = Buffer.from(headers.get(FRONTEND_PROOF)!, "base64url");
  return (publicKey: string) => {
    const key = crypto.createPublicKey({ key: Buffer.from(publicKey, "base64url"), format: "der", type: "spki" });
    const proof = more ? frontendProof(challenge, instance, ...more) : frontendProof(challenge, instance);
    return crypto.verify(null, proof, key, signature);
  };
}

async function watch(origin: string, challenge = CHALLENGE) {
  const abort = new AbortController();
  closers.push(() => abort.abort());
  const response = await fetch(origin + FRONTEND_WATCH_PATH, {
    headers: { [FRONTEND_HEADER]: challenge },
    signal: abort.signal,
  });
  const first = await response.body!.getReader().read();
  return { response, first: new TextDecoder().decode(first.value), publicKey: response.headers.get(FRONTEND_KEY)! };
}

describe("the watch request", () => {
  test("answers with the checkout's key and a signature over the challenge, and stays open", async () => {
    const { origin, logged } = await server();
    const { response, first, publicKey } = await watch(origin);
    expect(response.status).toBe(200);
    expect(response.headers.get("content-type")).toBe("text/event-stream");
    expect(response.headers.get(FRONTEND_HEADER)).toBe("instance-1");
    expect(first).toBe(": connected\n\n");
    // An Ed25519 SubjectPublicKeyInfo: twelve bytes of DER, then the key.
    const der = Buffer.from(publicKey, "base64url");
    expect(der.length).toBe(44);
    expect(der.subarray(0, 12).toString("hex")).toBe("302a300506032b6570032100");
    expect(verified(response.headers, CHALLENGE)(publicKey)).toBe(true);
    expect(verified(response.headers, "f".repeat(32))(publicKey)).toBe(false);
    expect(logged).toEqual([`[Agent] Frontend fingerprint ${frontendFingerprint(publicKey)}`]);
    expect(frontendFingerprint(publicKey)).toMatch(/^[0-9a-f]{4}( [0-9a-f]{4}){5}$/);
  });

  test("the same checkout keeps its key; another folder, or a new one at the same path, has another", async () => {
    const first = await server();
    const again = await server(first.root, first.keys, "instance-2");
    const other = await server(temp("other"), first.keys);
    const keyOf = async (origin: string) => (await watch(origin)).publicKey;
    const key = await keyOf(first.origin);
    expect(await keyOf(again.origin)).toBe(key);
    expect(await keyOf(other.origin)).not.toBe(key);
    const mode = (file: string) => fs.statSync(file).mode & 0o777;
    const files = fs.readdirSync(first.keys);
    expect(files).toHaveLength(2);
    if (process.platform !== "win32") {
      expect(mode(first.keys) & 0o077).toBe(0);
      for (const file of files) expect(mode(path.join(first.keys, file))).toBe(0o600);
    }
    // Asked again, the folder's key is read, not made anew.
    expect(worktreeKey(first.root, first.keys).publicKey).toBe(key);
    expect(fs.readdirSync(first.keys)).toHaveLength(2);
  });
});

describe("a signed response", () => {
  test("carries a signature over the challenge, the request and exactly the bytes answered", async () => {
    const { origin } = await server();
    const { publicKey } = await watch(origin);
    for (const [target, status, type, body] of [
      ["/src/main.tsx", 200, "text/javascript", "export const answer = 42;\n"],
      ["/logo.svg", 200, "image/svg+xml", "<svg></svg>"],
      ["/nope?x=1", 404, "text/plain", "missing"],
    ] as const) {
      const challenge = crypto.randomBytes(16).toString("hex");
      const response = await fetch(origin + target, { headers: { [FRONTEND_HEADER]: challenge } });
      const text = await response.text();
      expect([response.status, response.headers.get("content-type"), text]).toEqual([status, type, body]);
      expect(response.headers.get("cache-control")).toBe("no-store");
      expect(response.headers.get("content-length")).toBe(String(Buffer.byteLength(body)));
      const digest = crypto.createHash("sha256").update(text).digest("hex");
      expect(verified(response.headers, challenge, [target, status, type, digest])(publicKey)).toBe(true);
      // Any other body, request or challenge is not what was signed.
      const tampered = crypto.createHash("sha256").update(`${text} `).digest("hex");
      expect(verified(response.headers, challenge, [target, status, type, tampered])(publicKey)).toBe(false);
      expect(verified(response.headers, challenge, ["/other", status, type, digest])(publicKey)).toBe(false);
      expect(verified(response.headers, CHALLENGE, [target, status, type, digest])(publicKey)).toBe(false);
    }
  });

  test("what is signed is the compact JSON the app builds", () => {
    expect(new TextDecoder().decode(frontendProof("c", "i"))).toBe('["agent-frontend-v1","c","i",null,null,null,null]');
    expect(new TextDecoder().decode(frontendProof("c", "i", "/a?b=1", 200, "text/html", "ab12"))).toBe(
      '["agent-frontend-v1","c","i","/a?b=1",200,"text/html","ab12"]',
    );
  });
});

describe("requests that are not the app's", () => {
  test("pass through untouched without a well-formed challenge", async () => {
    const { origin, keys } = await server();
    const unasked: Record<string, string>[] = [
      {},
      { [FRONTEND_HEADER]: "nope" },
      { [FRONTEND_HEADER]: CHALLENGE.toUpperCase() },
    ];
    for (const headers of unasked) {
      const response = await fetch(`${origin}/src/main.tsx`, { headers });
      expect(await response.text()).toBe("export const answer = 42;\n");
      expect(response.headers.get(FRONTEND_PROOF)).toBeNull();
      expect(response.headers.get(FRONTEND_HEADER)).toBeNull();
    }
    expect(fs.readdirSync(keys)).toEqual([]);
  });

  test("the app only reads: anything but GET is refused before Vite sees it", async () => {
    const { origin } = await server();
    const response = await fetch(`${origin}/src/main.tsx`, {
      method: "POST",
      headers: { [FRONTEND_HEADER]: CHALLENGE },
    });
    expect(response.status).toBe(404);
    expect(await response.text()).toBe("");
  });
});

describe("the plugin", () => {
  test("is for the development server only", () => {
    const plugin = desktopFrontend(temp("plugin-keys"));
    expect(plugin.name).toBe("agent:desktop-frontend");
    expect(plugin.apply).toBe("serve");
    expect(typeof plugin.configureServer).toBe("function");
  });
});
