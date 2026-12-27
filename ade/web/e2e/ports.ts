import { createSocket } from "node:dgram";
import { once } from "node:events";
import { createServer } from "node:net";

// The app must bind TCP itself. Hold the same UDP port on loopback until startup completes, so
// competing Playwright workers cannot both probe a free TCP port and start an app on it.
// No datagrams are sent. The OS releases the reservation even if a worker crashes.
export async function reservePort(port: number) {
  if (!Number.isInteger(port) || port < 1 || port > 65535) throw new Error("Invalid ADE_E2E_PORT");
  const lock = createSocket("udp4");
  try {
    const listening = once(lock, "listening");
    lock.bind({ address: "127.0.0.1", port, exclusive: true });
    await listening;
  } catch (error) {
    lock.close();
    if ((error as NodeJS.ErrnoException).code === "EADDRINUSE") return;
    throw error;
  }
  try {
    if (await freePort(port)) return () => lock.close();
    lock.close();
  } catch (error) {
    lock.close();
    throw error;
  }
}

// Probe by binding locally. Never contact an existing server to find out what it is.
function freePort(port: number) {
  return new Promise<boolean>((resolve, reject) => {
    const probe = createServer((connection) => connection.destroy());
    probe.once("error", (error: NodeJS.ErrnoException) => {
      if (error.code === "EADDRINUSE") resolve(false);
      else reject(error);
    });
    probe.listen({ host: "127.0.0.1", port, exclusive: true }, () => probe.close(() => resolve(true)));
  });
}
