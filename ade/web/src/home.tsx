import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "./internationalization";
import { appVersion } from "./ipc";
import { webView } from "./web-view";

export function Home() {
  const t = useTranslation();
  const version = useQuery({ queryKey: ["version"], queryFn: appVersion });
  return (
    <main className="flex h-screen flex-col items-center justify-center gap-1">
      <h1 className="text-lg font-semibold">
        {t("Agent")} {version.data}
      </h1>
      <p className="text-sm text-secondary">{webView(navigator.userAgent)}</p>
    </main>
  );
}
