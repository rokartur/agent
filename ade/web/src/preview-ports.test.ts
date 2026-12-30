import { expect, it } from "vitest";
import { loopbackLink } from "./preview-ports";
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
