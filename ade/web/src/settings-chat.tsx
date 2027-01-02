// Settings → Chat, in T3 Code's order: the composer, follow-ups, where subagents and files open, where a thread opens,
// what a chat hides and what a screen reader hears. The CLI's own settings of a conversation follow. The rows' text is
// adapted from T3 Code, apps/web/src/components/settings/SettingsPanels.tsx (ChatSettingsPanel) at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useQuery } from "@tanstack/react-query";
import { AgentDefaults } from "./agent-defaults";
import { useTranslation } from "./internationalization";
import { settingsView } from "./ipc";
import { KeyRow } from "./settings-fields";
import { AdvancedSettings, SettingsGroup, SettingsSection } from "./settings-layout";
import { ChoiceRow, SwitchRow } from "./settings-rows";
import { fieldAnchor } from "./settings-sections";
import { SessionLimits } from "./settings-session-limits";
import { DEFAULT_DEVICE_PREFERENCES, devicePreferences, useDevicePreferences } from "./settings-store";
import { DEFAULT_SIDE_THREAD_OPEN_TARGET } from "./side-chat-model";
import { useSideThreadOpenTarget } from "./side-chat-prefs";

const modifier = navigator.userAgent.includes("Mac") ? "⌘" : "Ctrl";

export function ChatSettings({ project }: { project: string | undefined }) {
  const t = useTranslation();
  return (
    <>
      <ComposerSettings project={project} />
      <SettingsSection id="side-threads" title={t("Subagents and side chats")}>
        <SettingsGroup>
          <SideThreadsRow />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="file-links" title={t("File links")}>
        <SettingsGroup>
          <FileLinksRow />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="opening-threads" title={t("Opening threads")}>
        <SettingsGroup>
          <OpeningThreadsRow />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="activity" title={t("Activity")}>
        <SettingsGroup>
          <KeyRow path="tool_calls" />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="screen-reader" title={t("Screen reader")}>
        <SettingsGroup>
          <ScreenReaderRows />
        </SettingsGroup>
      </SettingsSection>
      <AgentDefaults area="chat" />
      <SessionLimits group="subagents" />
    </>
  );
}

function ComposerSettings({ project }: { project: string | undefined }) {
  const t = useTranslation();
  const {
    sendShortcut,
    followUpBehavior,
    followUpOverride,
    composerRichTextEnabled,
    showSkillsInSlashMenu,
    resizeImageAttachments,
  } = useDevicePreferences();
  const view = useQuery({ queryKey: ["settings", project ?? null], queryFn: () => settingsView(project ?? null) });
  // Until this device picks a shortcut, the chat project's enter_sends decides.
  const enterSends =
    view.data?.pages.flatMap((page) => page.fields).find((field) => field.path.join(".") === "enter_sends")?.value !==
    false;
  const shortcut = sendShortcut ?? (enterSends ? "enter" : "mod-enter");
  const followUps = {
    enter: t(
      "Queue follow-ups while the agent runs or steer the current run. Press {modifier} + Enter to do the opposite for one message.",
      { modifier },
    ),
    "mod-enter": t(
      "Queue follow-ups while the agent runs or steer the current run. Press {modifier} + Shift + Enter to do the opposite for one message.",
      { modifier },
    ),
    "mod-enter-multiline": t(
      "Queue follow-ups while the agent runs or steer the current run. Press {modifier} + Enter for single-line prompts or {modifier} + Shift + Enter for multiline prompts to do the opposite for one message.",
      { modifier },
    ),
  }[shortcut];
  return (
    <>
      <SettingsSection id="composer" title={t("Composer")}>
        <SettingsGroup>
          <SwitchRow
            id="composer-rich-text"
            title={t("Rich text composer")}
            description={t("Show formatted Markdown as you type.")}
            checked={composerRichTextEnabled}
            onChange={(on) => devicePreferences.set({ composerRichTextEnabled: on })}
            reset={
              composerRichTextEnabled !== DEFAULT_DEVICE_PREFERENCES.composerRichTextEnabled && {
                label: t("Reset rich text composer to default"),
                run: () => devicePreferences.reset(["composerRichTextEnabled"]),
              }
            }
          />
          <ChoiceRow
            id="send-shortcut"
            title={t("Send shortcut")}
            description={t("Choose when Enter sends a prompt or inserts a new line")}
            value={shortcut}
            options={[
              { value: "enter", label: "Enter" },
              { value: "mod-enter-multiline", label: t("{modifier} + Enter for multiline prompts", { modifier }) },
              { value: "mod-enter", label: t("{modifier} + Enter always", { modifier }) },
            ]}
            onChange={(value) => devicePreferences.set({ sendShortcut: value })}
            reset={
              sendShortcut !== null && {
                label: t("Reset send shortcut to default"),
                run: () => devicePreferences.reset(["sendShortcut"]),
              }
            }
          />
          <SwitchRow
            id="resize-image-attachments"
            title={t("Resize image attachments")}
            description={t(
              "Scale attached images to at most 2000px on the longest edge. Turn off to keep original dimensions up to 10 MB; some providers reject oversized images in long threads. Saved on this device.",
            )}
            checked={resizeImageAttachments}
            onChange={(on) => devicePreferences.set({ resizeImageAttachments: on })}
            reset={
              resizeImageAttachments !== DEFAULT_DEVICE_PREFERENCES.resizeImageAttachments && {
                label: t("Reset image attachment resizing to default"),
                run: () => devicePreferences.reset(["resizeImageAttachments"]),
              }
            }
          />
          <AdvancedSettings targetIds={["show-skills-in-slash-menu", fieldAnchor(["hidden_skills"])]}>
            <SwitchRow
              id="show-skills-in-slash-menu"
              title={t("Show skills in slash menu")}
              description={t("Also include skills in the / command menu. Skills always appear when you type $.")}
              checked={showSkillsInSlashMenu}
              onChange={(on) => devicePreferences.set({ showSkillsInSlashMenu: on })}
              reset={
                showSkillsInSlashMenu !== DEFAULT_DEVICE_PREFERENCES.showSkillsInSlashMenu && {
                  label: t("Reset skills in slash menu to default"),
                  run: () => devicePreferences.reset(["showSkillsInSlashMenu"]),
                }
              }
            />
            <KeyRow path="hidden_skills" />
          </AdvancedSettings>
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="follow-ups" title={t("Follow-ups")}>
        <SettingsGroup>
          <ChoiceRow
            id="follow-up-behavior"
            title={t("Follow-up behavior")}
            description={followUps}
            value={followUpBehavior}
            options={[
              { value: "queue", label: t("Queue") },
              { value: "steer", label: t("Steer") },
            ]}
            onChange={(value) => devicePreferences.set({ followUpBehavior: value })}
            reset={
              followUpOverride && {
                label: t("Reset follow-up behavior to default"),
                run: () => devicePreferences.reset(["followUpBehavior"]),
              }
            }
          />
        </SettingsGroup>
      </SettingsSection>
    </>
  );
}

function SideThreadsRow() {
  const t = useTranslation();
  const [target, set, reset] = useSideThreadOpenTarget();
  return (
    <ChoiceRow
      id="side-thread-open-target"
      title={t("Open subagents and side chats in")}
      description={
        target === "panel"
          ? t(
              "Where a click opens a subagent, a side chat, or a thread on a linked environment. {modifier}-click or middle-click opens it in the main view instead.",
              { modifier },
            )
          : t(
              "Where a click opens a subagent, a side chat, or a thread on a linked environment. {modifier}-click or middle-click opens it in the side panel instead.",
              { modifier },
            )
      }
      value={target}
      options={[
        { value: "panel", label: t("Side panel") },
        { value: "main", label: t("Main view") },
      ]}
      onChange={set}
      reset={
        target !== DEFAULT_SIDE_THREAD_OPEN_TARGET && {
          label: t("Reset where subagents and side chats open to default"),
          run: reset,
        }
      }
    />
  );
}

function FileLinksRow() {
  const t = useTranslation();
  const { fileLinkOpenTarget } = useDevicePreferences();
  return (
    <ChoiceRow
      id="file-link-open-target"
      title={t("Open file links in")}
      description={t("Where a click on a file in the chat opens it. The dialog leaves the side panel as it is.")}
      value={fileLinkOpenTarget}
      options={[
        { value: "dialog", label: t("Dialog") },
        { value: "panel", label: t("Side panel") },
      ]}
      onChange={(value) => devicePreferences.set({ fileLinkOpenTarget: value })}
      reset={
        fileLinkOpenTarget !== DEFAULT_DEVICE_PREFERENCES.fileLinkOpenTarget && {
          label: t("Reset where file links open to default"),
          run: () => devicePreferences.reset(["fileLinkOpenTarget"]),
        }
      }
    />
  );
}

function OpeningThreadsRow() {
  const t = useTranslation();
  const { openAtLastPrompt } = useDevicePreferences();
  return (
    <SwitchRow
      id="open-threads-at-last-user-message"
      title={t("Open threads at your last message")}
      description={t("Show your last message at the top with the reply below it, instead of jumping to the end.")}
      checked={openAtLastPrompt}
      onChange={(on) => devicePreferences.set({ openAtLastPrompt: on })}
      reset={
        openAtLastPrompt !== DEFAULT_DEVICE_PREFERENCES.openAtLastPrompt && {
          label: t("Reset open threads at your last message to default"),
          run: () => devicePreferences.reset(["openAtLastPrompt"]),
        }
      }
    />
  );
}

function ScreenReaderRows() {
  const t = useTranslation();
  const { screenReaderAnnouncements, screenReaderWindowTitle } = useDevicePreferences();
  return (
    <>
      <ChoiceRow
        id="screen-reader-announcements"
        title={t("Screen reader announcements")}
        description={t(
          "What a screen reader hears from the open thread: a turn starting, needing you, and ending. Status and messages adds what the agent writes before its last message. Everything adds each step.",
        )}
        width="w-48"
        value={screenReaderAnnouncements}
        options={[
          { value: "status", label: t("Status only") },
          { value: "messages", label: t("Status and messages") },
          { value: "everything", label: t("Everything") },
        ]}
        onChange={(value) => devicePreferences.set({ screenReaderAnnouncements: value })}
        reset={
          screenReaderAnnouncements !== DEFAULT_DEVICE_PREFERENCES.screenReaderAnnouncements && {
            label: t("Reset screen reader announcements to default"),
            run: () => devicePreferences.reset(["screenReaderAnnouncements"]),
          }
        }
      />
      <SwitchRow
        id="screen-reader-window-title"
        title={t("Screen reader window title")}
        description={t(
          "Start the window title with the thread's status, like Needs approval, and its name, so screen readers read them first when you switch apps. Taskbars, shared screens, and time trackers see it too.",
        )}
        checked={screenReaderWindowTitle}
        onChange={(on) => devicePreferences.set({ screenReaderWindowTitle: on })}
        reset={
          screenReaderWindowTitle !== DEFAULT_DEVICE_PREFERENCES.screenReaderWindowTitle && {
            label: t("Reset screen reader window title to default"),
            run: () => devicePreferences.reset(["screenReaderWindowTitle"]),
          }
        }
      />
    </>
  );
}
