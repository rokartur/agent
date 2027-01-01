// Whose settings the page edits, and where a value comes from: the sentence over a scoped section with this device
// and the chat's project to pick between, and the layers button of a generated row.
// Adapted from T3 Code, apps/web/src/components/settings/SettingsScopeSentence.tsx and SettingInheritance.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
// T3 Code picks an environment and a project from two menus; while no computer is linked ADE has this device and the
// chat's project alone, so the two are tabs, as the page had them. With linked computers the scopes are one menu
// (settings-hosts-view.tsx), handed in as `menu`.
import "./settings-page.css";
import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { Tabs, TabsList, TabsTrigger } from "@rokartur/ui/tabs";
import type { ReactNode } from "react";
import { useTranslation } from "./internationalization";
import { SettingsIcon } from "./settings-icons";
import type { FieldInheritance } from "./settings-inheritance";

/** The last folder of a path: how the page names a project. */
export function folderName(path: string) {
  return path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
}

export function SettingsScope({
  project,
  projectScope,
  select,
  notice,
  menu,
}: {
  /** The chat's project, when it has one. */
  project: string | undefined;
  projectScope: boolean;
  select: (project: boolean) => void;
  /** Where a change is saved, in the words of `settings_view`. */
  notice?: string;
  /** Takes the place of the tabs. */
  menu?: ReactNode;
}) {
  const t = useTranslation();
  return (
    <div className="settings-scope">
      <div className="settings-scope-sentence">
        <span>{t("Applying settings for")}</span>
        {menu ?? (
          <Tabs value={projectScope ? "project" : "device"} onValueChange={(next) => select(next === "project")}>
            <TabsList aria-label={t("Scope")} className="settings-scope-tabs">
              <TabsTrigger value="device" className="settings-scope-tab">
                {t("This device")}
              </TabsTrigger>
              {project && (
                <TabsTrigger value="project" className="settings-scope-tab">
                  {folderName(project)}
                </TabsTrigger>
              )}
            </TabsList>
          </Tabs>
        )}
      </div>
      <p className="settings-scope-notice">{notice}</p>
    </div>
  );
}

/** The layers button of a row: the chain its value comes down, and at device scope the project that overrides it. */
export function SettingInheritance({
  inheritance,
  describedBy,
  resetOverride,
  openProject,
}: {
  inheritance: FieldInheritance;
  /** The row's title. */
  describedBy?: string;
  /** Drops the project's own value, so this device's applies again. */
  resetOverride?: () => void;
  /** Shows the row at the project's scope. */
  openProject?: (path?: string) => void;
}) {
  const t = useTranslation();
  const summary = t(inheritance.message.source, inheritance.message.values);
  const { layers, overriddenBy } = inheritance;
  const effective = layers.findIndex((layer) => layer.effective);
  const accent = inheritance.state === "overridden" || overriddenBy.length > 0;
  return (
    <Popover>
      <PopoverTrigger
        render={<Button variant="ghost" size="icon-2xs" />}
        aria-label={t("{overrideSummary}. Show where this value comes from", { overrideSummary: summary })}
        aria-describedby={describedBy}
        title={summary}
        data-accent={accent ? "" : undefined}
        className="settings-micro"
      >
        <SettingsIcon name="layers" />
      </PopoverTrigger>
      <PopoverContent align="start" className="settings-inheritance">
        <div className="settings-inheritance-part">
          {layers.length === 0 ? (
            <p className="settings-row-description">{summary}</p>
          ) : (
            <ol role="list" className="settings-inheritance-layers">
              {layers.map((layer, index) => (
                <li key={layer.key} data-effective={layer.effective ? "" : undefined}>
                  <span>{layer.key === "device" || layer.key === "default" ? t(layer.label) : layer.label}</span>
                  <span className="settings-inheritance-value">
                    {/* A layer over the one in effect sets nothing; one under it may be hidden by it. */}
                    <span>{layer.value ?? (effective < 0 || index < effective ? t("Inherits") : "")}</span>
                    {layer.effective ? <SettingsIcon name="check" /> : <span className="settings-inheritance-spacer" />}
                  </span>
                </li>
              ))}
            </ol>
          )}
        </div>
        {overriddenBy.length > 0 && (
          <div className="settings-inheritance-part">
            <div className="settings-inheritance-overridden">
              <span>{t("Overridden by")}</span>
              {resetOverride && (
                <Button variant="ghost" size="xs" onClick={resetOverride}>
                  {overriddenBy.length === 1 ? t("Reset it") : t("Reset all")}
                </Button>
              )}
            </div>
            <ul className="settings-inheritance-projects">
              {overriddenBy.map((entry) => (
                <li key={entry.path ?? entry.project}>
                  {openProject ? (
                    <button
                      type="button"
                      className="settings-link"
                      title={entry.path}
                      onClick={() => openProject(entry.path)}
                    >
                      {entry.project}
                    </button>
                  ) : (
                    <span>{entry.project}</span>
                  )}
                  <span>{entry.value}</span>
                </li>
              ))}
            </ul>
          </div>
        )}
      </PopoverContent>
    </Popover>
  );
}
