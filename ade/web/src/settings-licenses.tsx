// Settings → About → Open source licenses: the row that opens the page, and the page with the notices the app
// ships, each with its text.
// Adapted from T3 Code, apps/web/src/components/settings/OpenSourceLicenses.tsx and SettingsPanels.tsx (the About
// row) at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
// T3 Code reads a manifest its build writes for every dependency. ADE's build writes none, so the page lists the
// notices kept in public/licenses and reads each text from there.
import "./settings-page.css";
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { useQuery } from "@tanstack/react-query";
import { useId, useState } from "react";
import { msg, useTranslation } from "./internationalization";
import { SettingsIcon } from "./settings-icons";
import { SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";

/** The app's name, where a message of T3 Code's names T3 Code. */
const APP_NAME = "Agent";

interface Notice {
  readonly name: string;
  readonly license: string;
  /** What the app takes from it. */
  readonly use: string;
  /** The notice's file in public/licenses. */
  readonly file: string;
}

const NOTICES: readonly Notice[] = [
  {
    name: "T3 Code",
    license: "MIT",
    use: msg("Parts of the interface are adapted from T3 Code."),
    file: "t3-code-MIT.txt",
  },
  { name: "lucide-static", license: "ISC", use: msg("Icons."), file: "lucide-static.txt" },
  { name: "Chromium", license: "BSD-3-Clause", use: msg("Icons."), file: "chromium.txt" },
  { name: "transcribe.cpp", license: "MIT", use: msg("Runs the local speech models."), file: "transcribe-cpp.txt" },
  {
    name: "audio.cpp",
    license: "Apache-2.0, GPL-3.0",
    use: msg("Runs the local voices, once one is downloaded."),
    file: "audio-cpp.txt",
  },
  { name: "ripgrep", license: "MIT", use: msg("Searches files for the agent."), file: "ripgrep-MIT.txt" },
  { name: "fd", license: "MIT", use: msg("Finds files for the agent."), file: "fd-MIT.txt" },
  { name: "jq", license: "MIT", use: msg("Reads JSON in the agent's commands."), file: "jq.txt" },
  {
    name: "Blood",
    license: "MIT, Unicode-3.0",
    use: msg("The agent's bgrep, bfd, bdu, bjq and bawk."),
    file: "blood.txt",
  },
];

async function noticeText(file: string): Promise<string> {
  const response = await fetch(new URL(`licenses/${file}`, document.baseURI));
  if (!response.ok) throw new Error(`${response.status} ${response.statusText}`.trim());
  const text = await response.text();
  // A server that answers every path with the app's page has no such file.
  if (/^\s*<!doctype html/i.test(text)) throw new Error("404");
  return text;
}

/** About's row: where the notices are. */
export function LicensesRow({ open }: { open: () => void }) {
  const t = useTranslation();
  return (
    <SettingsRow
      id="open-source-licenses"
      title={t("Open source licenses")}
      description={t("Notices for dependencies, assets, and optional tools used by {app}.", { app: APP_NAME })}
      control={
        <Button variant="secondary" size="sm" onClick={open}>
          {t("View licenses")}
        </Button>
      }
    />
  );
}

export function OpenSourceLicenses() {
  const t = useTranslation();
  const [shown, setShown] = useState<string | null>(null);
  return (
    <SettingsSection title={t("Third-party notices")}>
      <SettingsGroup>
        <ul className="settings-licenses">
          {NOTICES.map((notice) => (
            <LicenseNotice
              key={notice.file}
              notice={notice}
              open={shown === notice.file}
              toggle={() => setShown((file) => (file === notice.file ? null : notice.file))}
            />
          ))}
        </ul>
      </SettingsGroup>
    </SettingsSection>
  );
}

function LicenseNotice({ notice, open, toggle }: { notice: Notice; open: boolean; toggle: () => void }) {
  const t = useTranslation();
  const panel = useId();
  const text = useQuery({
    queryKey: ["settings-license", notice.file],
    queryFn: () => noticeText(notice.file),
    enabled: open,
    staleTime: Infinity,
    retry: false,
  });
  return (
    <li className="settings-license">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={open ? panel : undefined}
        className="settings-license-head"
        onClick={toggle}
      >
        <SettingsIcon name="chevron-right" />
        <span className="settings-license-name">{notice.name}</span>
        <Badge size="sm" className="settings-license-kind">
          {notice.license}
        </Badge>
      </button>
      <p>{t(notice.use)}</p>
      {open && (
        <div id={panel}>
          {text.data !== undefined ? (
            <pre>{text.data}</pre>
          ) : text.isError ? (
            <div className="settings-license-failed">
              <p role="alert">{t("Open-source notices are unavailable")}</p>
              <Button variant="secondary" size="xs" onClick={() => void text.refetch()}>
                {t("Try again")}
              </Button>
            </div>
          ) : (
            <p role="status">{t("Loading open-source notices…")}</p>
          )}
        </div>
      )}
    </li>
  );
}
