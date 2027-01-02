import { browserPreferences } from "./browser-prefs";

const SIGN_IN_HOSTS = new Set([
  "accounts.google.com",
  "appleid.apple.com",
  "login.microsoftonline.com",
  "auth.openai.com",
  "claude.ai",
]);
const SIGN_IN_PATH =
  /^\/(login|signin|sign_in|session|users\/sign_in|account\/signin)(\/|$)|\/(oauth2?|authorize|sso)(\/|$)/;

/** A sign-in on the web: the user's passkeys and password manager are in their own browser. A page of a server on this
 * computer is the project's, its own sign-in too. */
export function isSignInPage(url: string) {
  if (!URL.canParse(url)) return false;
  const { hostname, pathname } = new URL(url);
  if (!hostname.includes(".") || /^[\d.]+$|\.(localhost|local|test)$/.test(hostname)) return false;
  return (
    SIGN_IN_HOSTS.has(hostname) || /^(accounts|auth|login|signin|sso)\./.test(hostname) || SIGN_IN_PATH.test(pathname)
  );
}

/** Whether a page a program of a thread opens goes to the thread's browser: "Open links in" in Settings, Browser. */
export const opensInThread = (url: string) =>
  browserPreferences.get().openLinksIn === "builtin" && /^https?:\/\//.test(url) && !isSignInPage(url);
