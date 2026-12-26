import { describe, expect, test } from "vitest";
import { findSensitive } from "./broadcast";

const found = (text: string) => findSensitive(text).map(([start, end]) => text.slice(start, end));

describe("what Broadcast mode hides", () => {
  test("email addresses", () => {
    expect(found("Write to demo@example.org or first.last+tag@mail.example.co.uk today")).toEqual([
      "demo@example.org",
      "first.last+tag@mail.example.co.uk",
    ]);
  });

  test("IPv4 and IPv6 addresses", () => {
    expect(found("listening on 192.0.2.1 and 10.0.0.254")).toEqual(["192.0.2.1", "10.0.0.254"]);
    expect(found("peer 2001:db8:85a3::8a2e:370:7334 answered")).toEqual(["2001:db8:85a3::8a2e:370:7334"]);
    expect(found("loopback ::1")).toEqual(["::1"]);
  });

  test("API keys by their vendor prefix", () => {
    for (const key of [
      "sk-ant-api03-fakeSecret",
      "sk_live_0123456789abcdef",
      "ghp_0123456789abcdefABCDEF",
      "github_pat_11ABCDEFG0123456789",
      "glpat-0123456789abcdef",
      "xoxb-0123456789-abcdef",
      "AIzaSyA0123456789abcdef",
      "AKIA0123456789ABCDEF",
      "npm_0123456789abcdef",
      "hf_0123456789abcdef",
    ])
      expect(found(`key ${key} here`), key).toEqual([key]);
  });

  test("bearer tokens and assigned secrets, with the name that gives them away", () => {
    expect(found("Authorization: Bearer abc.def-ghi_123")).toEqual(["Bearer abc.def-ghi_123"]);
    expect(found('API_KEY="s3cr3t-value"')).toEqual(['API_KEY="s3cr3t-value']);
    expect(found("db_password = hunter2hunter2")).toEqual(["db_password = hunter2hunter2"]);
    expect(found("token: 0123456789")).toEqual(["token: 0123456789"]);
  });

  test("a JSON Web Token without a word that names it", () => {
    const token = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJhZGEifQ.c2lnbmF0dXJl-_x";
    expect(found(`session ${token} ended`)).toEqual([token]);
  });

  test("amounts of money", () => {
    expect(found("spent $12.50 of 40 USD")).toEqual(["$12.50", "40 USD"]);
    expect(found("costs €1,299.00")).toEqual(["€1,299.00"]);
  });

  test("ordinary text, versions and short words stay readable", () => {
    for (const text of [
      "Agent 0.1.149 on macOS 27.3",
      "ran 12 tests in 3.4s",
      "the token budget is large",
      "see docs/settings.md#language",
      "sk-short",
      "12:30 today",
    ])
      expect(found(text), text).toEqual([]);
  });

  test("a second call starts from the beginning of the text again", () => {
    expect(found("a@example.org")).toEqual(["a@example.org"]);
    expect(found("a@example.org")).toEqual(["a@example.org"]);
  });
});
