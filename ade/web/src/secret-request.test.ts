import { expect, test, vi } from "vitest";
import { acceptPastedKey, fillSecretRequest, secretRequest } from "./secret-request";

test("only a question of Agent's own is a secret card, and only a web address becomes its link", () => {
  const card = {
    label: "Token",
    url: "https://example.com",
    fields: [{ name: "value", label: "Token" }],
    single: true,
  };
  expect(secretRequest({ "x-ade-secret": card })).toEqual({
    ...card,
    references: false,
    fields: [{ name: "value", label: "Token", placeholder: "", secret: true, optional: false }],
  });
  expect(secretRequest({ "x-ade-secret": { ...card, url: "javascript:alert(1)" } })?.url).toBe("");
  for (const schema of [null, undefined, "x", {}, { "x-ade-secret": {} }, { "x-ade-secret": { fields: [] } }])
    expect(secretRequest(schema)).toBeNull();
});

test("a pasted key goes to the open card of its own session until that card closes", () => {
  const [first, second] = [vi.fn(() => true), vi.fn(() => false)];
  const close = acceptPastedKey("a", first);
  expect([fillSecretRequest("b", "k"), fillSecretRequest("a", "k")]).toEqual([false, true]);
  const closeSecond = acceptPastedKey("a", second);
  close();
  expect(fillSecretRequest("a", "k")).toBe(false);
  expect(second).toHaveBeenCalledWith("k");
  closeSecond();
  expect(fillSecretRequest("a", "k")).toBe(false);
});
