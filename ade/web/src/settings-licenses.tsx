// Settings → About → Open source licenses: the row that opens the page, and the page with the notices the app
// ships, each with its text.
// Adapted from T3 Code, apps/web/src/components/settings/OpenSourceLicenses.tsx and SettingsPanels.tsx (the About
// row) at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
// The npm packages and Rust crates come from the manifest npm-licenses.ts writes, the rest from public/licenses.
import "./settings-page.css";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useQuery } from "@tanstack/react-query";
import { useId, useState } from "react";
import type { NoticeManifest } from "../npm-licenses";
import { notify } from "./add-project-toasts";
import { Fold } from "./fold";
import { msg, useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { SettingsIcon } from "./settings-icons";
import { SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import { searchNotices } from "./settings-licenses-model";
import { Tip } from "./tooltip";

/** The app's name, where a message of T3 Code's names T3 Code. */
const APP_NAME = "Agent";

interface Notice {
  readonly name: string;
  readonly version?: string;
  readonly license: string;
  /** The part of the app it is in, as T3 Code says it. */
  readonly part: string;
  /** The project's page. */
  readonly source?: string;
  /** What the app takes from it, for a notice kept by hand. */
  readonly use?: string;
  /** The notice's file in public/licenses, or its text. */
  readonly file?: string;
  readonly text?: string;
}

const WEB = msg("Web");
const DESKTOP = msg("Desktop");

const NOTICES: readonly Notice[] = [
  {
    name: "T3 Code",
    license: "MIT",
    part: WEB,
    source: "https://github.com/pingdotgg/t3code",
    use: msg("Parts of the interface are adapted from T3 Code."),
    file: "t3-code-MIT.txt",
  },
  {
    name: "refurnish",
    license: "MIT",
    part: WEB,
    use: msg("The sidebar's list is adapted from refurnish."),
    file: "refurnish-MIT.txt",
  },
  {
    name: "lucide-static",
    license: "ISC",
    part: WEB,
    source: "https://github.com/lucide-icons/lucide",
    use: msg("Icons."),
    file: "lucide-static.txt",
  },
  { name: "Chromium", license: "BSD-3-Clause", part: WEB, use: msg("Icons."), file: "chromium.txt" },
  {
    name: "transcribe.cpp",
    license: "MIT",
    part: DESKTOP,
    source: "https://github.com/handy-computer/transcribe.cpp",
    use: msg("Runs the local speech models."),
    file: "transcribe-cpp.txt",
  },
  {
    name: "audio.cpp",
    license: "Apache-2.0, GPL-3.0",
    part: DESKTOP,
    source: "https://github.com/pingdotgg/audio.cpp",
    use: msg("Runs the local voices, once one is downloaded."),
    file: "audio-cpp.txt",
  },
  {
    name: "ripgrep",
    license: "MIT",
    part: DESKTOP,
    source: "https://github.com/BurntSushi/ripgrep",
    use: msg("Searches files for the agent."),
    file: "ripgrep-MIT.txt",
  },
  {
    name: "fd",
    license: "MIT",
    part: DESKTOP,
    source: "https://github.com/sharkdp/fd",
    use: msg("Finds files for the agent."),
    file: "fd-MIT.txt",
  },
  {
    name: "jq",
    license: "MIT",
    part: DESKTOP,
    source: "https://github.com/jqlang/jq",
    use: msg("Reads JSON in the agent's commands."),
    file: "jq.txt",
  },
  {
    name: "Blood",
    license: "MIT, Unicode-3.0",
    part: DESKTOP,
    use: msg("The agent's bgrep, bfd, bdu, bjq and bawk."),
    file: "blood.txt",
  },
];

async function licenseFile(file: string): Promise<string> {
  const response = await fetch(new URL(`licenses/${file}`, document.baseURI));
  if (!response.ok) throw new Error(`${response.status} ${response.statusText}`.trim());
  const text = await response.text();
  // A server that answers every path with the app's page has no such file.
  if (/^\s*<!doctype html/i.test(text)) throw new Error("404");
  return text;
}

async function allNotices(): Promise<Notice[]> {
  const { packages, crates, texts, versions } = JSON.parse(await licenseFile("packages.json")) as NoticeManifest;
  const kept = NOTICES.map((notice) => ({ ...notice, version: versions[notice.name] }));
  const npm = packages.map((each) => ({ ...each, part: WEB }));
  const rust = crates.map((each) => ({
    ...each,
    part: DESKTOP,
    text: each.texts.map((place) => texts[place]).join("\n\n"),
  }));
  return [...kept, ...npm, ...rust].toSorted((a, b) => a.name.localeCompare(b.name, "en"));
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
  const [query, setQuery] = useState("");
  const [shown, setShown] = useState<string | null>(null);
  const notices = useQuery({
    queryKey: ["settings-licenses"],
    queryFn: allNotices,
    staleTime: Infinity,
    retry: false,
  });
  const all = notices.data ?? [];
  const found = searchNotices(all, query);
  return (
    <SettingsSection
      title={t("Third-party notices")}
      headerAction={
        notices.data && <LicenseSearch query={query} setQuery={setQuery} found={found.length} total={all.length} />
      }
    >
      <SettingsGroup>
        {notices.isPending && <p className="settings-licenses-note">{t("Loading open-source notices…")}</p>}
        {notices.isError && <Unavailable again={() => void notices.refetch()} />}
        {notices.data && found.length === 0 && (
          <p className="settings-licenses-note" data-empty>
            {t("No licenses match that search.")}
          </p>
        )}
        {found.length > 0 && (
          <ul className="settings-licenses">
            {found.map((notice) => {
              const key = `${notice.part}:${notice.name}@${notice.version}`;
              return (
                <LicenseNotice
                  key={key}
                  notice={notice}
                  open={shown === key}
                  toggle={() => setShown((old) => (old === key ? null : key))}
                />
              );
            })}
          </ul>
        )}
      </SettingsGroup>
    </SettingsSection>
  );
}

function LicenseSearch({
  query,
  setQuery,
  found,
  total,
}: {
  query: string;
  setQuery: (query: string) => void;
  found: number;
  total: number;
}) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <div className="flex items-center gap-2">
      <span className="text-xs whitespace-nowrap text-muted tabular-nums">
        {found === total
          ? t("{count} notices", { count: total })
          : t("{filtered} of {total}", { filtered: found, total })}
      </span>
      {open ? (
        <div className="relative w-44 animate-rise">
          <SettingsIcon name="search" className="pointer-events-none absolute top-2 left-2.5 size-3 text-muted" />
          <Input
            autoFocus
            type="search"
            label={t("Search open-source licenses")}
            hideLabel
            placeholder={t("Search licenses")}
            value={query}
            className="min-h-7 pr-2 pl-7"
            onChange={(event) => setQuery(event.currentTarget.value)}
            onBlur={() => !query && setOpen(false)}
            onKeyDown={(event) => {
              if (event.key !== "Escape" || event.nativeEvent.isComposing) return;
              event.preventDefault();
              event.stopPropagation();
              event.currentTarget.closest<HTMLElement>("[role=dialog]")?.focus();
              setQuery("");
              setOpen(false);
            }}
          />
        </div>
      ) : (
        <Tip label={t("Search licenses")}>
          <button
            type="button"
            className="settings-micro"
            aria-label={t("Search open-source licenses")}
            onClick={() => setOpen(true)}
          >
            <SettingsIcon name="search" />
          </button>
        </Tip>
      )}
    </div>
  );
}

function LicenseNotice({ notice, open, toggle }: { notice: Notice; open: boolean; toggle: () => void }) {
  const t = useTranslation();
  const panel = useId();
  const { name, version, license, part, source, use, file, text } = notice;
  const read = useQuery({
    queryKey: ["settings-license", file],
    queryFn: () => licenseFile(file!),
    enabled: open && !!file,
    staleTime: Infinity,
    retry: false,
  });
  const words = file ? read.data : text || t("The package comes without the text of its license.");
  return (
    <li>
      <div className="settings-license">
        <button
          type="button"
          aria-expanded={open}
          aria-controls={open ? panel : undefined}
          className="settings-license-head"
          onClick={toggle}
        >
          <SettingsIcon name="chevron-right" />
          <span className="settings-license-name">
            <span>{name}</span>
            {version && <code>{version}</code>}
          </span>
          <span className="settings-license-kind">
            {license} · {t(part)}
          </span>
        </button>
        {source && (
          <button
            type="button"
            className="settings-micro"
            title={t("Project source")}
            aria-label={t("View project source for {name}", { name })}
            onClick={() =>
              void openLink("", source).catch((error: unknown) => notify({ type: "error", title: String(error) }))
            }
          >
            <SettingsIcon name="external-link" />
          </button>
        )}
      </div>
      {/* A notice is read from the app itself, so it opens at the height of its text. */}
      <Fold open={open && !(file && read.isPending)} id={panel}>
        {words === undefined ? (
          <Unavailable again={() => void read.refetch()} />
        ) : (
          <div className="settings-license-text">
            {use && <p>{t(use)}</p>}
            <pre>{words}</pre>
          </div>
        )}
      </Fold>
    </li>
  );
}

function Unavailable({ again }: { again: () => void }) {
  const t = useTranslation();
  return (
    <div className="settings-licenses-note flex flex-wrap gap-x-3">
      <p role="alert">{t("Open-source notices are unavailable")}</p>
      <button type="button" className="settings-link" onClick={again}>
        {t("Try again")}
      </button>
    </div>
  );
}
