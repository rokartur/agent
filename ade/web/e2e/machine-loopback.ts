import { networkInterfaces } from "node:os";
import { connect, createServer, type Server } from "node:net";

/** A local IPv4 address other than loopback that can open a connection to 127.0.0.1. */
export async function otherAddress(): Promise<string | null> {
  const probe = createServer((socket) => socket.destroy());
  await new Promise<void>((done) => probe.listen(0, "127.0.0.1", done));
  const port = (probe.address() as { port: number }).port;
  const candidates = Object.values(networkInterfaces())
    .flat()
    .filter((address) => address && address.family === "IPv4" && !address.internal)
    .map((address) => address!.address);
  let found: string | null = null;
  for (const localAddress of candidates) {
    const reached = await new Promise<boolean>((done) => {
      const socket = connect({ host: "127.0.0.1", port, localAddress });
      socket.setTimeout(500, () => done(false));
      socket.once("connect", () => done(true)).once("error", () => done(false));
      socket.once("close", () => socket.destroy());
    });
    if (reached) {
      found = localAddress;
      break;
    }
  }
  probe.close();
  return found;
}

/** Listens on loopback at `from` and passes each connection to `host`:`to` from `source`. */
export function relay(from: number, to: number, source: string, target = "127.0.0.1") {
  const servers: Server[] = [];
  for (const host of ["127.0.0.1", "::1"]) {
    const server = createServer((inbound) => {
      const outbound = connect({ host: target, port: to, localAddress: source });
      const end = () => {
        inbound.destroy();
        outbound.destroy();
      };
      inbound.on("error", end).on("close", end);
      outbound.on("error", end).on("close", end);
      inbound.pipe(outbound);
      outbound.pipe(inbound);
    });
    server.on("error", () => {});
    server.listen(from, host);
    servers.push(server);
  }
  return () => servers.forEach((server) => server.close());
}
