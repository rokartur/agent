// Appearance → Interface: contrast, glass, widths, what the thread details card and a sidebar row show, and how a reply
// reads. The rows, their text and order are T3 Code's, apps/web/src/components/settings/AppearanceSettingsPanel.tsx and
// PanelAnimationsPreview.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useState, type CSSProperties } from "react";
import { Slider } from "./appearance-controls";
import { DEFAULT_SETTINGS, INTERFACE_ADVANCED, LIMITS, ROWS, type Effective, type Settings } from "./appearance-model";
import type { AppearanceStore } from "./appearance-store";
import { useTranslation } from "./internationalization";
import { AdvancedSettings, SettingResetButton, SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import { ChoiceRow, SwitchRow } from "./settings-rows";
import { EffortDisplayRow, RenderMathRow } from "./settings-transcript";
import { SidebarLayoutRow } from "./sidebar-layout-editor";
import { ThreadDetailsItemsRow } from "./thread-details-items";

const percent = (value: number) => `${value}%`;

export function InterfaceSettings({
  shown,
  effective,
  store,
  threads,
}: {
  shown: Settings;
  effective: Effective;
  store: AppearanceStore;
  /** Whether the rows about threads are drawn; the phone has no thread details card and no sidebar. */
  threads: boolean;
}) {
  const t = useTranslation();
  const changed = (key: keyof Settings) => shown[key] !== DEFAULT_SETTINGS[key];
  const reset = (key: keyof Settings, label: string) => changed(key) && { label, run: () => store.reset([key]) };
  return (
    <SettingsSection id="interface" title={t("Interface")}>
      <SettingsGroup>
        <SettingsRow
          id={ROWS.contrast}
          title={t("Contrast")}
          description={t("Adjust the contrast of colors and borders across the interface.")}
          reset={
            changed("contrast") && (
              <SettingResetButton label={t("Reset contrast to default")} onReset={() => store.reset(["contrast"])} />
            )
          }
          control={
            <Slider
              label={t("Contrast")}
              value={shown.contrast}
              min={LIMITS.contrast[0]}
              max={LIMITS.contrast[1]}
              step={5}
              format={percent}
              onPreview={(contrast) => store.preview({ contrast })}
              onCommit={(contrast) => store.update({ contrast })}
            />
          }
        />
        <SettingsRow
          id={ROWS.glass}
          title={t("Glass opacity")}
          description={t("Higher values make menus, dialogs, and the composer more solid.")}
          reset={
            changed("glass") && (
              <SettingResetButton label={t("Reset glass opacity to default")} onReset={() => store.reset(["glass"])} />
            )
          }
          control={
            <Slider
              label={t("Glass opacity")}
              value={shown.glass}
              min={LIMITS.glass[0]}
              max={LIMITS.glass[1]}
              step={5}
              format={percent}
              onPreview={(glass) => store.preview({ glass })}
              onCommit={(glass) => store.update({ glass })}
            />
          }
        />
        <SwitchRow
          id={ROWS.sharedPanelWidth}
          title={t("Shared panel width")}
          description={t("Use one right panel width in every thread. When off, each thread keeps its own width.")}
          checked={shown.sharedPanelWidth}
          onChange={(sharedPanelWidth) => store.update({ sharedPanelWidth })}
          reset={reset("sharedPanelWidth", t("Reset shared panel width to default"))}
        />
        <ChoiceRow
          id={ROWS.chatWidth}
          title={t("Chat width")}
          description={t("Set how wide messages and the composer can grow on large screens.")}
          value={shown.chatWidth}
          shown={shown.chatWidth === "comfortable" ? t("Comfortable") : undefined}
          options={[
            { value: "comfortable", label: t("Comfortable (default)") },
            { value: "wide", label: t("Wide") },
            { value: "full", label: t("Full") },
          ]}
          onChange={(chatWidth) => store.update({ chatWidth })}
          reset={reset("chatWidth", t("Reset chat width to default"))}
        />
        <ChoiceRow
          id={ROWS.htmlPreviewWidth}
          title={t("HTML preview width")}
          description={t("Let HTML previews in a chat grow wider than its messages, which stay centered.")}
          value={shown.htmlPreviewWidth}
          shown={shown.htmlPreviewWidth === "chat" ? t("Match chat") : undefined}
          options={[
            { value: "chat", label: t("Match chat (default)") },
            { value: "wide", label: t("Wide") },
            { value: "full", label: t("Full") },
          ]}
          onChange={(htmlPreviewWidth) => store.update({ htmlPreviewWidth })}
          reset={reset("htmlPreviewWidth", t("Reset HTML preview width to default"))}
        />
        {threads && (
          <>
            <ThreadDetailsItemsRow />
            <SidebarLayoutRow />
            <EffortDisplayRow />
            <RenderMathRow />
          </>
        )}
        <AdvancedSettings targetIds={INTERFACE_ADVANCED}>
          <SettingsRow
            id={ROWS.panelAnimation}
            title={t("Panel animations")}
            description={
              effective.reducedMotion
                ? t("Motion is reduced, so panels open and close at once.")
                : t("Set how fast panels open and close.")
            }
            reset={
              changed("panelMotionMs") && (
                <SettingResetButton
                  label={t("Reset panel animations to default")}
                  onReset={() => store.reset(["panelMotionMs"])}
                />
              )
            }
            control={
              <>
                <PanelAnimationsPreview duration={effective.panelMotionMs} />
                <Slider
                  label={t("Panel animations")}
                  value={shown.panelMotionMs}
                  min={LIMITS.panelMotionMs[0]}
                  max={LIMITS.panelMotionMs[1]}
                  step={25}
                  format={(value) => `${value} ms`}
                  onPreview={(panelMotionMs) => store.preview({ panelMotionMs })}
                  onCommit={(panelMotionMs) => store.update({ panelMotionMs })}
                />
              </>
            }
          />
          <ChoiceRow
            id={ROWS.environmentIdentification}
            title={t("Environment identification")}
            description={t("Choose how Dev and Nightly environments are identified.")}
            value={shown.environmentIdentification}
            options={[
              { value: "artwork", label: t("Artwork") },
              { value: "pill", label: t("Version pill") },
              { value: "none", label: t("None") },
            ]}
            onChange={(environmentIdentification) => store.update({ environmentIdentification })}
            reset={reset("environmentIdentification", t("Reset environment identification to default"))}
          />
          <SwitchRow
            id={ROWS.composerContext}
            title={t("Composer context")}
            description={t("Keep branch and worktree controls below the composer after a thread starts.")}
            checked={shown.persistComposerContextStrip}
            onChange={(persistComposerContextStrip) => store.update({ persistComposerContextStrip })}
            reset={reset("persistComposerContextStrip", t("Reset composer context to default"))}
          />
          <ChoiceRow
            id={ROWS.highContrast}
            title={t("High contrast")}
            description={
              effective.highContrast
                ? t("On: contrast is at least 150% and the focus ring is heavier.")
                : t("Follows your system's high-contrast setting.")
            }
            value={shown.highContrast}
            options={[
              { value: "system", label: t("System") },
              { value: "on", label: t("On") },
            ]}
            onChange={(highContrast) => store.update({ highContrast })}
            reset={reset("highContrast", t("Reset high contrast to default"))}
          />
          <ChoiceRow
            id={ROWS.reducedMotion}
            title={t("Reduce motion")}
            description={
              effective.reducedMotion
                ? t("On: nothing animates, and panels open at once.")
                : t("Follows your system's reduce-motion setting.")
            }
            value={shown.reducedMotion}
            options={[
              { value: "system", label: t("System") },
              { value: "on", label: t("On") },
            ]}
            onChange={(reducedMotion) => store.update({ reducedMotion })}
            reset={reset("reducedMotion", t("Reset reduce motion to default"))}
          />
        </AdvancedSettings>
      </SettingsGroup>
    </SettingsSection>
  );
}

/** The window in small: pressing it closes and opens its sidebar, terminal and right panel at the chosen speed. */
function PanelAnimationsPreview({ duration }: { duration: number }) {
  const t = useTranslation();
  const [open, setOpen] = useState(true);
  return (
    <button
      type="button"
      aria-label={t("Replay panel animation preview")}
      data-testid="panel-demo"
      data-open={open}
      className="appearance-panel-demo"
      style={{ "--demo-duration": `${duration}ms` } as CSSProperties}
      onClick={() => setOpen(!open)}
    >
      <span aria-hidden className="appearance-demo-sidebar" />
      <span aria-hidden className="appearance-demo-chat">
        <span className="appearance-demo-lines">
          <span />
          <span className="w-4/5" />
          <span className="w-3/5" />
        </span>
        <span className="appearance-demo-terminal" />
      </span>
      <span aria-hidden className="appearance-demo-panel" />
    </button>
  );
}
