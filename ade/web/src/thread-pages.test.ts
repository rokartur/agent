import { afterEach, expect, test } from "vitest";
import { browserPreferences } from "./browser-prefs";
import { isSignInPage, opensInThread } from "./thread-pages";

afterEach(() => browserPreferences.reset(["openLinksIn"]));

test("a sign-in goes to the user's own browser, a project's own pages do not", () => {
  for (const url of [
    "https://accounts.google.com/o/oauth2/auth?client_id=x",
    "https://github.com/login/device",
    "https://github.com/login",
    "https://claude.ai/oauth/authorize?code=true",
    "https://auth.openai.com/log-in",
    "https://gitlab.com/users/sign_in",
    "https://gitlab.example.com/oauth/authorize",
    "https://login.company.example/start",
  ])
    expect(isSignInPage(url), url).toBe(true);
  for (const url of [
    "http://localhost:5173/login",
    "http://127.0.0.1:3000/oauth/callback",
    "http://app.localhost:3000/login",
    "https://github.com/rokartur/agent",
    "https://github.com/loginov/repo",
    "https://example.com/docs/authorized",
    "not a url",
  ])
    expect(isSignInPage(url), url).toBe(false);
});

test("pages stay in the system's browser until the setting says otherwise", () => {
  expect(opensInThread("http://localhost:5173/")).toBe(false);
  browserPreferences.set({ openLinksIn: "builtin" });
  expect(opensInThread("http://localhost:5173/")).toBe(true);
  expect(opensInThread("https://github.com/login/device")).toBe(false);
  expect(opensInThread("file:///tmp/a.html")).toBe(false);
});
