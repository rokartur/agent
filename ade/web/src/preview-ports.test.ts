import { expect, it } from "vitest";
import { loopbackLink } from "./preview-ports";
it("preserves the path and resolves the effective web port", () => {
  expect(loopbackLink("http://localhost/")?.port).toBe(80);
  expect(loopbackLink("https://[::1]/")?.port).toBe(443);
  const link = loopbackLink("http://127.0.0.1:8080/a%20b?q=2#id");
  expect(link?.port).toBe(8080);
  expect(link?.url.href).toBe("http://127.0.0.1:8080/a%20b?q=2#id");
});
it("forwards only loopback web links without credentials", () => {
  for (const raw of [
    "bad",
    "ws://localhost:1234",
    "http://localhost.example:443",
    "https://u:p@localhost:443",
    "http://localhost:0",
    "http://localhost:65536",
    "http://192.168.1.1:3000",
  ])
    expect(loopbackLink(raw)).toBeNull();
});
