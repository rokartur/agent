// The development server's side of View → Use Custom Frontend…, after T3 Code's `apps/web/vite/desktopFrontend.ts` and
// `packages/shared/src/devProxy.ts` at 3f4e5a2. Runs in Vite's process, not in the page: `vite.config.ts` adds
// `desktopFrontend()` to its plugins.
//
// The app asks the server who it is before it loads anything from it (ade/tauri/src/desktop/frontend.rs): each request
// carries a fresh challenge, and the server signs the challenge together with exactly what it answered. So nothing on
// the network between the two can change what the app's frame runs, and a different checkout at the same address is a
// different identity. T3 Code signs with ML-DSA-44; the app verifies with `ring`, so this is Ed25519.
import * as crypto from "node:crypto";
import * as fs from "node:fs";
import type * as http from "node:http";
import * as os from "node:os";
import * as path from "node:path";
import type { Plugin } from "vite";

/** Carries the challenge to the server and its instance id back. */
export const FRONTEND_HEADER = "x-agent-desktop-frontend";
export const FRONTEND_KEY = "x-agent-frontend-key";
export const FRONTEND_PROOF = "x-agent-frontend-proof";
/** The app holds this request open; when it ends, the server is gone. */
export const FRONTEND_WATCH_PATH = "/@agent/desktop-frontend";
/** The app treats a silent watch connection as gone after three missed heartbeats. */
export const FRONTEND_HEARTBEAT_MS = 15_000;
/** Signed responses are held whole on both sides, so they have a size limit. */
export const FRONTEND_MAX_BYTES = 64 * 1024 * 1024;
const PROOF_VERSION = "agent-frontend-v1";

/** What the server signs: the challenge and its instance, and for a response also what was asked and answered. */
export function frontendProof(
  challenge: string,
  instance: string,
  url?: string,
  status?: number,
  type?: string,
  digest?: string,
): Uint8Array {
  return new TextEncoder().encode(
    JSON.stringify([PROOF_VERSION, challenge, instance, url ?? null, status ?? null, type ?? null, digest ?? null]),
  );
}

/** The first 24 hex digits of the SHA-256 of the encoded key, in groups of four: short enough to compare by eye. */
export function frontendFingerprint(publicKey: string): string {
  const digest = crypto.createHash("sha256").update(publicKey).digest("hex");
  return digest.slice(0, 24).replace(/.{4}(?=.)/g, "$& ");
}

export type FrontendIdentity = { key: crypto.KeyObject; publicKey: string; fingerprint: string };

/**
 * The checkout's key, made on first use. It is kept outside the folder Vite serves, and named after the folder's own
 * identity on disk: a new checkout at a reused path must not inherit the trust given to the previous one.
 */
export function worktreeKey(root: string, directory: string): FrontendIdentity {
  const { dev, ino, birthtimeMs } = fs.statSync(root);
  const id = crypto
    .createHash("sha256")
    .update(JSON.stringify([root, dev, ino, birthtimeMs]))
    .digest("hex");
  const file = path.join(directory, `${id}.pem`);
  fs.mkdirSync(directory, { recursive: true, mode: 0o700 });
  if (!fs.existsSync(file)) {
    const { privateKey } = crypto.generateKeyPairSync("ed25519");
    fs.writeFileSync(file, privateKey.export({ format: "pem", type: "pkcs8" }), { flag: "wx", mode: 0o600 });
  }
  const key = crypto.createPrivateKey(fs.readFileSync(file));
  const publicKey = crypto.createPublicKey(key).export({ format: "der", type: "spki" }).toString("base64url");
  return { key, publicKey, fingerprint: frontendFingerprint(publicKey) };
}

const sign = (proof: Uint8Array, key: crypto.KeyObject) => crypto.sign(null, proof, key).toString("base64url");

type Next = (error?: unknown) => void;

/**
 * Connect middleware, first in Vite's chain. A request without a well-formed challenge is not the app's and passes
 * through untouched. `log` gets the fingerprint each time the app connects, for the person to compare.
 */
export function desktopFrontendMiddleware(options: {
  root: string;
  keyDirectory: string;
  log: (message: string) => void;
  /** Stands for this run of the server; a restarted server is another instance. */
  instance?: string;
}) {
  let identity: FrontendIdentity | undefined;
  const instance = options.instance ?? crypto.randomUUID();
  return (req: http.IncomingMessage, res: http.ServerResponse, next: Next) => {
    const challenge = req.headers[FRONTEND_HEADER];
    if (typeof challenge !== "string" || !/^[a-f0-9]{32}$/.test(challenge)) return next();
    const url = req.url ?? "/";
    if (req.method !== "GET") {
      res.writeHead(404).end();
      return;
    }
    const { key, publicKey, fingerprint } = (identity ??= worktreeKey(options.root, options.keyDirectory));
    res.setHeader("Cache-Control", "no-store");
    res.setHeader(FRONTEND_HEADER, instance);
    if (url === FRONTEND_WATCH_PATH) {
      options.log(`[Agent] Frontend fingerprint ${fingerprint}`);
      res.setHeader(FRONTEND_KEY, publicKey);
      res.setHeader(FRONTEND_PROOF, sign(frontendProof(challenge, instance), key));
      // The app holds this connection: its end says this Vite process is gone, and the app then waits for the same
      // key to answer here again before it loads the page anew.
      res.setHeader("Content-Type", "text/event-stream");
      res.setHeader("Cache-Control", "no-store, no-transform");
      res.write(": connected\n\n");
      const heartbeat = setInterval(() => res.write(": ping\n\n"), FRONTEND_HEARTBEAT_MS);
      res.on("close", () => clearInterval(heartbeat));
      return;
    }

    // Sign the response Vite makes. Modules usually arrive in `end()`, but static files are streamed, and the app
    // checks the bytes before it serves them: so the body is held until it is whole.
    const chunks: Buffer[] = [];
    let size = 0;
    const end = res.end.bind(res);
    const writeHead = res.writeHead;
    // Vite's static file middleware calls `writeHead` before it pipes the file.
    res.writeHead = ((
      status: number,
      reason?: string | http.OutgoingHttpHeaders | http.OutgoingHttpHeader[],
      supplied?: http.OutgoingHttpHeaders | http.OutgoingHttpHeader[],
    ) => {
      res.statusCode = status;
      const headers = typeof reason === "string" ? supplied : reason;
      if (Array.isArray(headers)) {
        for (let index = 0; index + 1 < headers.length; index += 2) {
          res.setHeader(String(headers[index]), headers[index + 1] as http.OutgoingHttpHeader);
        }
      } else if (headers) {
        for (const [name, value] of Object.entries(headers)) {
          if (value !== undefined) res.setHeader(name, value);
        }
      }
      return res;
    }) as typeof res.writeHead;
    res.write = ((
      chunk: string | Uint8Array,
      encoding?: BufferEncoding | ((error?: Error | null) => void),
      callback?: (error?: Error | null) => void,
    ) => {
      const buffer =
        typeof chunk === "string"
          ? Buffer.from(chunk, typeof encoding === "string" ? encoding : undefined)
          : Buffer.from(chunk);
      size += buffer.length;
      if (size <= FRONTEND_MAX_BYTES) chunks.push(buffer);
      if (typeof encoding === "function") encoding();
      else callback?.();
      return true;
    }) as typeof res.write;
    res.end = ((
      chunk?: string | Uint8Array | (() => void),
      encoding?: BufferEncoding | (() => void),
      callback?: () => void,
    ) => {
      if (chunk != null && typeof chunk !== "function") {
        res.write(chunk, typeof encoding === "string" ? encoding : "utf8");
      }
      res.writeHead = writeHead;
      if (size > FRONTEND_MAX_BYTES) {
        chunks.length = 0;
        res.statusCode = 502;
        res.removeHeader("Content-Length");
      }
      const body = chunks.length === 1 ? chunks[0]! : Buffer.concat(chunks);
      const type = String(res.getHeader("Content-Type") ?? "");
      const digest = crypto.createHash("sha256").update(body).digest("hex");
      res.setHeader(FRONTEND_PROOF, sign(frontendProof(challenge, instance, url, res.statusCode, type, digest), key));
      // The held body is sent as one piece, whatever length the streamed one announced.
      res.setHeader("Content-Length", body.length);
      const done = typeof chunk === "function" ? chunk : typeof encoding === "function" ? encoding : callback;
      return end(body, done);
    }) as typeof res.end;
    next();
  };
}

/** Adds the identity to a Vite development server. The keys live in `~/.agents/frontend-keys` unless told otherwise. */
export function desktopFrontend(keyDirectory = path.join(os.homedir(), ".agents", "frontend-keys")): Plugin {
  return {
    name: "agent:desktop-frontend",
    apply: "serve",
    configureServer(server) {
      server.middlewares.use(
        desktopFrontendMiddleware({
          root: server.config.root,
          keyDirectory,
          log: (message) => server.config.logger.info(message),
        }),
      );
    },
  };
}
