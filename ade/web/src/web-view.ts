/** The system web view the window is drawn in. WebKit hides its version from pages. */
export function webView(userAgent: string): string {
  const edge = /\bEdg\/([\d.]+)/.exec(userAgent);
  return edge ? `WebView2 ${edge[1]}` : "WebKit";
}
