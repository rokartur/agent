// The MCP App frame's pure parts and its notices rendered to a string. The frame, the served document and the bridge
// over a real origin run in the app, where mcp-app.e2e.ts drives them.
import { describe, expect, test } from "vitest";
import { newProof } from "./mcp-app-frame.tsx";

describe("the frame (MCP-01, MCP-02)", () => {
  test("a proof is 128 random bits, never the same twice", () => {
    let next = 0;
    const counting = (bytes: Uint8Array) => bytes.forEach((_, index) => (bytes[index] = next++));
    expect(newProof(counting)).toBe("000102030405060708090a0b0c0d0e0f");
    expect(newProof()).toMatch(/^[0-9a-f]{32}$/);
    expect(newProof()).not.toBe(newProof());
  });
});
