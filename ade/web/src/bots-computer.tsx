// The bot's browser and device, watched live. The browser is a native view over the page: this file only says where it
// goes. Leaving the page puts it out of sight, where it still draws, so the bot can go on.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { browserPlace } from "./browser-ipc";
import { botsBrowser, type Bot } from "./bots-ipc";
import { Empty, type Acts } from "./bots-parts";
import { useTranslation } from "./internationalization";

const DevicePanel = lazy(async () => ({ default: (await import("./device-panel")).DevicePanel }));
/** Where Rust puts a tab nobody looks at (`BrowserBounds::beside`). */
export const BESIDE = { x: -10_000, y: 0, width: 1280, height: 800 };
const OVER = '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], [data-slot$="popup"]';

export function BotComputer({ bot, acts }: { bot: Bot; acts: Acts }) {
  const t = useTranslation();
  const client = useQueryClient();
  const [address, setAddress] = useState("https://");
  const key = ["bots", "browser", bot.id];
  const tab = useQuery({ queryKey: key, queryFn: () => botsBrowser(bot.id, ""), refetchInterval: 3000 });
  const { taken } = bot.computer;
  return (
    <div className="bots-computer">
      <div className="bots-bar">
        <p role="status" className="min-w-0 flex-1 text-sm">
          {taken
            ? t("You have the browser and the device. The bot waits.")
            : t("The bot has the browser and the device.")}
        </p>
        <Button
          size="sm"
          variant={taken ? "primary" : "secondary"}
          disabled={!!acts.busy}
          onClick={() => void acts.change({ type: "take", bot: bot.id, on: !taken })}
        >
          {taken ? t("Hand them back") : t("Take over")}
        </Button>
      </div>
      <form
        className="bots-bar"
        onSubmit={(event) => {
          event.preventDefault();
          void acts.run(() => botsBrowser(bot.id, address)).then(() => client.invalidateQueries({ queryKey: key }));
        }}
      >
        <div className="flex-1">
          <Input
            label={t("Address")}
            hideLabel
            placeholder="https://"
            value={address}
            onChange={(event) => setAddress(event.target.value)}
          />
        </div>
        <Button size="sm" type="submit" variant="secondary">
          {tab.data ? t("Go") : t("Open its browser")}
        </Button>
      </form>
      {tab.data ? (
        <Stage key={tab.data} tab={tab.data} />
      ) : (
        <Empty title={t("Its browser is closed. It opens when the bot or you open a page.")} />
      )}
      {bot.computer.device && (
        <div className="bots-device">
          <Suspense fallback={<p role="status">{t("Reading devices…")}</p>}>
            <DevicePanel threadId={`bot-${bot.id}`} />
          </Suspense>
        </div>
      )}
    </div>
  );
}

function Stage({ tab }: { tab: string }) {
  const t = useTranslation();
  const stage = useRef<HTMLDivElement>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    const element = stage.current;
    if (!element) return;
    let last = "";
    const place = () => {
      const box = element.getBoundingClientRect();
      // The native view draws over everything, so it steps aside for a dialog or a menu.
      const covered = [...document.querySelectorAll(OVER)].some((one) => one.getClientRects().length > 0);
      const shown = !covered && box.width > 0 && box.height > 0;
      const bounds = shown ? { x: box.x, y: box.y, width: box.width, height: box.height } : BESIDE;
      const key = JSON.stringify(bounds);
      if (key === last) return;
      last = key;
      browserPlace(tab, bounds).then(
        () => setError(""),
        (failure: unknown) => setError(String(failure)),
      );
    };
    place();
    const size = new ResizeObserver(place);
    size.observe(element);
    const popups = new MutationObserver(place);
    popups.observe(document.body, { childList: true, subtree: true });
    window.addEventListener("resize", place);
    return () => {
      size.disconnect();
      popups.disconnect();
      window.removeEventListener("resize", place);
      void browserPlace(tab, BESIDE).catch(() => {});
    };
  }, [tab]);
  return (
    <>
      {error && <p role="alert">{error}</p>}
      <div ref={stage} role="region" aria-label={t("The bot's browser")} className="bots-stage" />
    </>
  );
}
