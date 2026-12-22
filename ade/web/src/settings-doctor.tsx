import { ProviderMaintenance } from "./provider-maintenance";
// Doctor in Settings: the store's report, its repairs and the check of the CLI's accounts sit under Diagnostics,
// where T3 Code's Maintenance lists its database storage. Another file draws the three sections
// (doctor-settings.tsx); this says where they go and what the search knows of them.
import "./settings-page.css";
import { lazy, Suspense } from "react";
import { msg, useTranslation } from "./internationalization";
import type { SettingsSectionDefinition } from "./settings-sections";

const DoctorSettings = lazy(async () => ({ default: (await import("./doctor-settings")).DoctorSettings }));

/** The section the report follows. */
export const DOCTOR_SECTION = "diagnostics";

/** The report's three sections, each found by the id of its element. The words are the app's own: T3 Code has none. */
export const DOCTOR_SEARCH: NonNullable<SettingsSectionDefinition["search"]> = [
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

function Doctor() {
  const t = useTranslation();
  return (
    <Suspense
      fallback={
        <p role="status" className="settings-waiting">
          {t("Checking the store…")}
        </p>
      }
    >
      <DoctorSettings />
    </Suspense>
  );
}

/** `section` with the report under its own content and the report's rows after its own in the search. */
export function withDoctor(section: SettingsSectionDefinition): SettingsSectionDefinition {
  const { render } = section;
  return {
    ...section,
    search: [...(section.search ?? []), ...DOCTOR_SEARCH],
    render: (context) => (
      <>
        {render?.(context)}
        <ProviderMaintenance compact />
        <Doctor />
      </>
    ),
  };
}
