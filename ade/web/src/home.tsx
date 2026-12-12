import { useQuery } from "@tanstack/react-query";
import { chromiumVersion } from "./chromium";
import { appVersion } from "./ipc";

export function Home() {
  const version = useQuery({ queryKey: ["version"], queryFn: appVersion });
  return (
    <main className="flex h-screen flex-col items-center justify-center gap-1 font-sans">
      <h1 className="text-lg font-semibold">ADE {version.data}</h1>
      <p className="text-sm text-neutral-500">Chromium {chromiumVersion(navigator.userAgent)}</p>
    </main>
  );
}
