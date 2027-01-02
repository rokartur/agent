// The year in Agent: a start page, then the story, after T3 Code at 3f4e5a2 (MIT, public/licenses/t3-code-MIT.txt).
// The year of this computer alone, so T3 Code's list of machines and its connect buttons are not here.
import { buttonClass } from "@rokartur/ui/button";
import { useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import { useEffect, useEffectEvent, useMemo, useState, type ReactNode } from "react";
import { isMac } from "../browser-keys";
import { useLocale, useTranslation } from "../internationalization";
import { deviceName, sessions } from "../ipc";
import { usageSummary } from "../usage-ipc";
import { browserZone, readAliases, readPrices, resolveAliases } from "../usage-model";
import { WRAPPED_FROM, WRAPPED_UNTIL, WRAPPED_YEAR } from "./everyone";
import { wrappedHistory } from "./ipc";
import { thisMachine } from "./machines";
import { buildWrappedReport, WRAPPED_MIN_PROMPTS, type WrappedReport } from "./report";
import { AGENT_MARK } from "./scene";
import { ENDING } from "./slides";
import { cssVars, isKeyForDialog } from "./stage";
import { WrappedStory } from "./story";

const START_CSS = `
.wr-mark{animation:wrMark 720ms cubic-bezier(.22,1,.36,1) both}
.wr-mirror{animation:wrMirror 720ms cubic-bezier(.22,1,.36,1) both}
@keyframes wrMark{from{transform:translate3d(0,100%,0)}to{transform:translate3d(0,0,0)}}
@keyframes wrMirror{from{transform:translate3d(0,-100%,0) scaleY(-1)}to{transform:translate3d(0,0,0) scaleY(-1)}}
@media (prefers-reduced-motion:reduce){.wr-mark,.wr-mirror{animation-duration:1ms}}
html[data-reduced-motion="true"] :is(.wr-mark,.wr-mirror){animation-duration:1ms}
`;

function Mark({ className }: { className: string }) {
  const { x, y, w, h, paths } = AGENT_MARK;
  return (
    <svg
      viewBox={`${x} ${y} ${w} ${h}`}
      preserveAspectRatio="xMinYMax meet"
      aria-hidden="true"
      className={cn("block h-[clamp(132px,33vh,420px)] w-auto max-w-full fill-current", className)}
    >
      {paths.map((path) => (
        <path key={path.d} {...path} />
      ))}
    </svg>
  );
}

/** The first slide: a sentence, Agent's mark on its own reflection, and what to do next. */
export function StartSlide({ title, note, actions }: { title: string; note: ReactNode; actions: ReactNode }) {
  return (
    <div
      className="absolute inset-0 overflow-hidden px-[clamp(24px,4.4vw,88px)] font-sans"
      style={{
        background: ENDING.bg,
        color: ENDING.ink,
        ...cssVars({
          "--accent": ENDING.accent,
          "--accent-foreground": "#FFFFFF",
          "--ghost-ink": ENDING.ink,
          "--ghost-hover": "rgba(28,16,54,.1)",
          "--ghost-pressed": "rgba(28,16,54,.16)",
        }),
      }}
    >
      <style>{START_CSS}</style>
      <h1
        className={cn(
          "-ml-[0.03em] max-w-[11em] text-[clamp(40px,min(8.2vw,15vh),150px)] leading-none font-bold tracking-[-0.05em] text-balance",
          isMac() ? "pt-[clamp(54px,8vh,92px)]" : "pt-[clamp(34px,7vh,80px)]",
        )}
      >
        {title}
      </h1>
      <div className="absolute inset-x-0 bottom-[32vh] flex items-end justify-between gap-8 overflow-hidden px-[inherit]">
        <Mark className="wr-mark text-[#3B1A9E]" />
        <div className="hidden max-h-[36vh] max-w-[32em] overflow-y-auto pb-5 text-right sm:block">{note}</div>
      </div>
      <div className="absolute inset-x-0 top-[68vh] bottom-0 overflow-hidden border-t-[3px] border-[#3B1A9E] bg-[#C6B1FA] px-[inherit]">
        <div className="mask-[linear-gradient(rgb(0_0_0/0.42),transparent_44%)] sm:mask-[linear-gradient(rgb(0_0_0/0.42),transparent_72%)]">
          <Mark className="wr-mirror text-[#3B1A9E]" />
        </div>
      </div>
      <div className="absolute inset-x-0 bottom-0 flex flex-col gap-4 px-[inherit] pb-[clamp(20px,4vh,44px)]">
        <div className="max-h-[24vh] overflow-y-auto sm:hidden">{note}</div>
        {actions}
      </div>
    </div>
  );
}

/** This computer's year, counted here from what Rust read on its disk. */
function useYear() {
  const t = useTranslation();
  const history = useQuery({
    queryKey: ["wrapped"],
    queryFn: () => wrappedHistory(resolveAliases(readAliases()), readPrices()),
    staleTime: Infinity,
    retry: false,
  });
  // The slide of the machine is left out when Usage cannot be read, and the rest of the year is still told.
  const usage = useQuery({
    queryKey: ["wrapped", "usage"],
    queryFn: () => usageSummary([WRAPPED_FROM, WRAPPED_UNTIL], resolveAliases(readAliases()), readPrices()),
    staleTime: Infinity,
    retry: false,
  });
  const name = useQuery({ queryKey: ["device-name"], queryFn: deviceName, staleTime: Infinity });
  const label = name.data || t("This computer");
  const report = useMemo((): WrappedReport | undefined => {
    if (!history.data || usage.isPending) return undefined;
    const counted = buildWrappedReport(history.data, browserZone());
    const machines = thisMachine(label, WRAPPED_FROM, history.data.spend, usage.data);
    return { ...counted, ...(machines && { machines }) };
  }, [history.data, usage.data, usage.isPending, label]);
  return {
    label,
    report,
    unread: history.data?.unread ?? 0,
    error: history.error,
    retry: () => void history.refetch(),
  };
}

export default function WrappedPage({ close }: { close: () => void }) {
  // The story keeps the report it started with, and nothing follows the threads while it plays.
  const [playing, setPlaying] = useState<WrappedReport>();
  const titles = useQuery({ queryKey: ["sessions"], queryFn: sessions }).data;
  const threadTitles = useMemo(() => new Map(titles?.map(({ id, title }) => [id, title])), [titles]);
  return (
    <div data-wrapped className="fixed inset-0 z-50">
      {playing ? (
        <WrappedStory
          report={playing}
          threadTitles={threadTitles}
          appearance={document.documentElement.dataset.theme === "dark" ? "dark" : "light"}
          onClose={close}
        />
      ) : (
        <StartPage onStart={setPlaying} close={close} />
      )}
    </div>
  );
}

function StartPage({ onStart, close }: { onStart: (report: WrappedReport) => void; close: () => void }) {
  const t = useTranslation();
  const { formattingLocale } = useLocale();
  const { label, report, unread, error, retry } = useYear();
  const tooFew = !!report && report.prompts < WRAPPED_MIN_PROMPTS;
  const ready = report && !tooFew ? report : undefined;

  const onKey = useEffectEvent((event: KeyboardEvent) => {
    if (event.defaultPrevented || event.isComposing || event.repeat || isKeyForDialog(event)) return;
    if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
    if (event.key === "Escape") close();
    else if (event.key === "Enter" && ready && !(event.target instanceof Element && event.target.closest("button"))) {
      onStart(ready);
    }
  });
  useEffect(() => {
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const note = error
    ? String(error)
    : tooFew
      ? t("You sent {count} prompts from this computer in {year}. Your year needs at least {least}.", {
          count: report.prompts.toLocaleString(formattingLocale),
          year: String(WRAPPED_YEAR),
          least: WRAPPED_MIN_PROMPTS,
        })
      : label;
  return (
    <StartSlide
      title={tooFew ? t("Not enough prompts.") : t("Your year in Agent.")}
      note={
        <>
          <p role={error ? "alert" : "status"} className="leading-snug font-semibold">
            {note}
          </p>
          {unread > 0 && (
            <p className="leading-snug">{t("Threads that could not be read: {count}", { count: unread })}</p>
          )}
        </>
      }
      actions={
        <div className="flex items-center justify-between gap-2 sm:justify-end">
          <button type="button" className={buttonClass({ variant: "ghost", size: "lg" })} onClick={close}>
            {t("Back")}
          </button>
          {error ? (
            <button type="button" className={buttonClass({ size: "lg" })} onClick={retry}>
              {t("Retry")}
            </button>
          ) : (
            !tooFew && (
              <button
                type="button"
                className={buttonClass({ size: "lg" })}
                disabled={!ready}
                onClick={() => ready && onStart(ready)}
              >
                {ready ? t("Start") : t("Reading your year…")}
              </button>
            )
          )}
        </div>
      }
    />
  );
}
