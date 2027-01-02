import type { QueryClient } from "@tanstack/react-query";

/** A cached query outlives its component by `gcTime`, and a function in its options keeps that component's whole scope:
 * each thread left in the last 5 minutes stayed in memory. The next observer or fetch brings its own options. */
export function dropUnusedOptions(client: QueryClient) {
  client.getQueryCache().subscribe(({ type, query }) => {
    if (type !== "observerRemoved" && type !== "updated") return;
    if (query.getObserversCount() > 0 || query.state.fetchStatus !== "idle") return;
    // Without `gcTime` a shorter one would grow to the default 5 minutes.
    query.setOptions({ queryKey: query.queryKey, gcTime: query.gcTime });
  });
}
