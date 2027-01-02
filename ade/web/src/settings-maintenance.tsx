// Settings → Maintenance and its detail page Diagnostics: updates, background activity, what agents may report, triage
// and Doctor's report of the store. The page follows T3 Code's Maintenance panel,
// apps/web/src/components/settings/SettingsPanels.tsx, and its search words are settingsSearch.ts's, both at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { lazy, Suspense } from "react";
import { BackgroundSettings } from "./background-settings";
import { TELEMETRY_EXPORT_ID } from "./diagnostics-otlp";
import { DiagnosticsPage } from "./diagnostics-page";
import { DiagnosticsSettings, InstallDetails } from "./diagnostics-settings";
import type { StartTriage } from "./diagnostics-triage";
import { msg } from "./internationalization";
import { SettingsLoading } from "./settings-layout";
import type { SettingsSectionDefinition } from "./settings-sections";

const DoctorSettings = lazy(async () => ({ default: (await import("./doctor-settings")).DoctorSettings }));

const MAINTENANCE_SECTION = "maintenance";
const DIAGNOSTICS_SECTION = "diagnostics-details";

const SEARCH: NonNullable<SettingsSectionDefinition["search"]> = [
  {
    id: "provider-update-checks",
    title: msg("Provider update checks"),
    searchTerms: [msg("cli versions update available model catalog new models")],
  },
  {
    id: "continue-threads-after-server-update",
    title: msg("Continue threads after restarts"),
    searchTerms: [
      msg("resume running active interrupted work restart reboot machine crash desktop update automatically"),
    ],
  },
  {
    id: "background-activity",
    title: msg("Background activity"),
    searchTerms: [
      msg(
        "balanced performance battery saver advanced git fetch provider health refresh host power monitor idle policy",
      ),
      msg("custom profile pause locked low power battery interval"),
    ],
  },
  {
    id: "keep-awake-while-agents-work",
    title: msg("Keep awake while agents work"),
    searchTerms: [msg("caffeinate sleep prevent stay awake power laptop lid inhibit")],
  },
  {
    id: "git-fetch-interval",
    title: msg("Git fetch interval"),
    searchTerms: [msg("automatic remote branch refresh background credentials security keys seconds off")],
  },
  {
    id: "keep-working-without-the-window",
    title: msg("Keep working after the window closes"),
    searchTerms: [
      msg(
        "background hide close window bots routines scheduled tasks keep running in system tray menu bar minimize server agents remote",
      ),
    ],
  },
  {
    id: "start-agent-at-login",
    title: msg("Start Agent at login"),
    searchTerms: [msg("autostart launch startup boot login item background")],
  },
  {
    id: "agent-feedback",
    title: msg("Agent feedback"),
    searchTerms: [msg("report bug problem agent team send feedback agents tools automatic when i ask")],
  },
  {
    id: "view-diagnostics",
    title: msg("Diagnostics"),
    searchTerms: [
      msg("logs traces processes resource history failures spans cpu memory"),
      msg("Live Processes"),
      msg("Latest Failures"),
      msg("Most Common Failures"),
      msg("Slowest Spans"),
      msg("Top Span Names"),
      msg("Resource monitor"),
      msg("Host & collection"),
      msg("Resource timeline"),
      msg("Live process tree"),
      msg("Instrumented application I/O"),
    ],
  },
  {
    id: "triage",
    title: msg("Triage"),
    searchTerms: [msg("log version policy troubleshooting support")],
  },
  {
    id: "doctor-database",
    title: msg("Database"),
    searchTerms: [msg("doctor store index sessions transcripts copies storage disk size check")],
  },
  {
    id: "doctor-repairs",
    title: msg("Repairs"),
    searchTerms: [msg("doctor repair fix reclaim index space restrict permissions restore sessions delete copies")],
  },
  {
    id: "doctor-accounts",
    title: msg("Accounts"),
    searchTerms: [msg("doctor check accounts providers login agent cli")],
  },
];

/** `triage` says which agent a triage session runs and how the window shows a session. */
export function maintenanceSections(triage: StartTriage): SettingsSectionDefinition[] {
  return [
    {
      id: MAINTENANCE_SECTION,
      title: msg("Maintenance"),
      group: "more",
      icon: "wrench",
      aliases: ["diagnostics", "background", "Background activity"],
      search: SEARCH,
      render: (context) => (
        <>
          <BackgroundSettings />
          <DiagnosticsSettings
            triage={{
              ...triage,
              // The session shows in the window, so the page that started it steps aside first.
              openSession: (id) => {
                context.close();
                triage.openSession(id);
              },
            }}
            onOpenDetails={() => context.open(DIAGNOSTICS_SECTION)}
          />
          <Suspense fallback={<SettingsLoading />}>
            <DoctorSettings />
          </Suspense>
        </>
      ),
    },
    {
      id: DIAGNOSTICS_SECTION,
      title: msg("Diagnostics"),
      group: "more",
      icon: "activity",
      scope: "device",
      parent: MAINTENANCE_SECTION,
      layout: "fill",
      search: [
        {
          id: TELEMETRY_EXPORT_ID,
          title: msg("OpenTelemetry export"),
          searchTerms: [msg("OTel OTLP telemetry export endpoints logs traces metrics Grafana")],
        },
        {
          id: "recent-log",
          title: msg("Recent log"),
          searchTerms: [msg("log version policy troubleshooting support")],
        },
      ],
      render: () => (
        <DiagnosticsPage>
          <InstallDetails />
        </DiagnosticsPage>
      ),
    },
  ];
}
