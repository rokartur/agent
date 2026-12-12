/** The Chromium version in a user agent string, or `undefined` when it names none. */
export function chromiumVersion(userAgent: string) {
  return userAgent.match(/Chrome\/([\d.]+)/)?.[1];
}
