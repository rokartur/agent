// The paired device's service worker (MOB-02, MOB-03, MOB-04). It keeps the app's own files so the app opens without
// the computer, and takes what the system's share sheet sends. It never keeps an answer of the computer: nothing under
// /client/ is cached here, and private sessions' data never passes through it.
const SHELL = "agent-mobile-shell-v1";
const SHARE = "agent-mobile-share";
const PAGE = "/mobile.html";

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches
      .open(SHELL)
      .then((cache) => cache.addAll([PAGE, "/mobile.webmanifest", "/mobile-icon.svg"]))
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((names) =>
        Promise.all(
          names
            .filter((name) => name.startsWith("agent-mobile-shell-") && name !== SHELL)
            .map((name) => caches.delete(name)),
        ),
      )
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (event) => {
  const request = event.request;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;
  if (request.method === "POST" && url.pathname === "/mobile-share") {
    event.respondWith(share(request));
    return;
  }
  if (request.method !== "GET" || url.pathname.startsWith("/client/")) return;
  if (request.mode === "navigate") {
    event.respondWith(page(request));
    return;
  }
  if (
    url.pathname.startsWith("/assets/") ||
    /^\/mobile[\w.-]*$/.test(url.pathname) ||
    url.pathname.startsWith("/licenses/")
  ) {
    event.respondWith(asset(request));
  }
});

/** The page from the computer when it answers, so a new build arrives at once; otherwise the kept one. */
async function page(request) {
  const cache = await caches.open(SHELL);
  try {
    const response = await fetch(request);
    if (response.ok && response.type === "basic") await cache.put(PAGE, response.clone());
    return response;
  } catch {
    return (await cache.match(PAGE)) ?? Response.error();
  }
}

/** Hashed bundle files never change: kept once, served from the cache after. */
async function asset(request) {
  const cache = await caches.open(SHELL);
  const kept = await cache.match(request);
  if (kept) return kept;
  const response = await fetch(request);
  if (response.ok && response.type === "basic") await cache.put(request, response.clone());
  return response;
}

/** Keeps what was shared until the app reads it once, then sends the app there. */
async function share(request) {
  try {
    const form = await request.formData();
    const cache = await caches.open(SHARE);
    for (const old of await cache.keys()) await cache.delete(old);
    const files = [];
    let index = 0;
    for (const file of form.getAll("files")) {
      if (!(file instanceof File) || !file.size) continue;
      const key = `/mobile-share/file/${index++}`;
      await cache.put(
        key,
        new Response(file, { headers: { "Content-Type": file.type || "application/octet-stream" } }),
      );
      files.push({ key, name: file.name || `file-${index}`, type: file.type });
    }
    const text = (name) => (typeof form.get(name) === "string" ? String(form.get(name)).slice(0, 20000) : "");
    const meta = { title: text("title"), text: text("text"), url: text("url"), files };
    await cache.put(
      "/mobile-share/meta",
      new Response(JSON.stringify(meta), { headers: { "Content-Type": "application/json" } }),
    );
    for (const client of await self.clients.matchAll({ type: "window" })) client.postMessage({ type: "shared" });
  } catch {
    // A share the browser could not read leaves nothing behind; the app opens as usual.
  }
  return Response.redirect(`${PAGE}#/`, 303);
}
