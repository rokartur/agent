// The component kit's own text (a dialog's close button, a copied table, the message box's hints) in this window's
// language. Only the parts ADE draws are here; the rest of the kit keeps its English.
import { en, UiLocaleProvider, type UiMessages } from "@rokartur/ui/locale";
import { useMemo, type ReactNode } from "react";
import { useTranslation, type Translate } from "./internationalization";

const number = (value: number) => value.toLocaleString("en-US");

export function uiMessages(t: Translate): UiMessages {
  return {
    ...en,
    checkbox: { label: t("Checkbox") },
    searchField: { clear: t("Clear search") },
    alert: { dismiss: (title) => t("Dismiss: {title}", { title }) },
    dialog: { close: t("Close dialog") },
    select: { placeholder: t("Select an option") },
    combobox: {
      placeholder: t("Search or select…"),
      empty: t("No matches found"),
      clear: t("Clear selection"),
      options: (label) => t("{label} options", { label }),
    },
    toastStack: {
      label: t("Notifications"),
      dismiss: t("Dismiss notification"),
      tones: {
        success: t("Success"),
        info: t("Info"),
        warning: t("Warning"),
        error: t("Error"),
        loading: t("In progress"),
      },
    },
    commandPalette: {
      placeholder: t("Search commands"),
      label: t("Command palette"),
      actionsGroup: t("Actions"),
      clear: t("Clear search"),
      close: t("Close command palette"),
      results: t("Command results"),
      empty: t("No matching actions"),
      emptyHint: t("Try a different word or clear the search."),
    },
    codeViewer: {
      ...en.codeViewer,
      text: t("Text"),
      code: (label) => t("{label} code", { label }),
      showLess: t("Show less"),
      showAll: (lines) => t("Show all {count} lines", { count: lines }),
      copy: t("Copy code"),
      download: (filename) => t("Download {filename}", { filename }),
      wrap: t("Wrap lines"),
      unwrap: t("Don’t wrap lines"),
      loading: t("Loading"),
      failed: t("Failed"),
    },
    markdown: {
      linkTo: (text) => t("Link to {text}", { text }),
      table: t("Table"),
      copyTable: t("Copy table"),
      tableCopied: t("Table copied"),
      copyMarkdown: t("Copy as Markdown"),
      copyCsv: t("Copy as CSV"),
      alerts: {
        note: t("Note"),
        tip: t("Tip"),
        important: t("Important"),
        warning: t("Warning"),
        caution: t("Caution"),
      },
      openImage: (alt) => (alt ? t("Open image: {name}", { name: alt }) : t("Open image")),
      footnotes: t("Footnotes"),
      backToReference: (index) => t("Back to reference {index}", { index }),
    },
    promptInput: {
      ...en.promptInput,
      message: t("Message"),
      uploadFailed: t("Upload failed"),
      uploadError: t("Couldn’t upload"),
      untitled: t("Untitled"),
      unsupported: t("This file type isn’t supported"),
      tooLarge: (size) => t("Larger than {size}", { size }),
      tooMany: (max) => t("You can attach up to {count} files", { count: max }),
      notAdded: (name, reason) => t("{name} not added. {reason}.", { name: name || t("File"), reason }),
      pasteAttached: t("Long paste added as an attachment"),
      filesAttached: (count) => (count === 1 ? t("1 file attached") : t("{count} files attached", { count })),
      sendFailed: t("Couldn’t send. Your message is back in the box."),
      overLimit: (max) => t("Your message is over {count} characters", { count: number(max) }),
      waitingUploads: t("Waiting for files to finish uploading"),
      failedUploads: t("Retry or remove the files that didn’t upload"),
      queued: t("Message queued. It sends when the reply finishes."),
      sent: t("Message sent"),
      stopped: t("Stopped"),
      enterHint: t("Press Enter to send and Shift Enter for a new line."),
      modEnterHint: t("Press Command or Control Enter to send."),
      drop: t("Drop files to attach"),
      uploading: (progress) =>
        progress === undefined ? t("Uploading") : t("Uploading {percent}%", { percent: progress }),
      lines: (count) => (count === 1 ? t("1 line") : t("{count} lines", { count: number(count) })),
      remove: (name) => t("Remove {name}", { name }),
      preview: (name) => t("Preview {name}", { name }),
      retry: (name) => t("Retry {name}", { name }),
      pastedText: t("Pasted text"),
      pastedDescription: (detail) =>
        t("{detail}. Long pastes are sent as a file so the message stays readable.", { detail }),
      close: t("Close"),
      insertAsText: t("Insert as text"),
      mentions: t("Mentions"),
      commands: t("Commands"),
      mentionAdded: (label) => t("{label} added", { label }),
      suggestions: (count) => (count === 1 ? t("1 suggestion") : t("{count} suggestions", { count })),
      suggestionsLabel: t("Suggestions"),
      usageLimits: t("Usage limits"),
      tokenKinds: {
        input: t("Input"),
        cached: t("Cached input"),
        output: t("Output"),
        reasoning: t("Reasoning"),
      },
      contextUsed: (percent) => t("{percent}% of context used", { percent }),
      contextWindow: t("Context window"),
      percentUsed: (percent) => t("{percent}% used", { percent }),
      tokensLeft: (tokens) => t("{tokens} left", { tokens }),
      tokenBreakdown: t("Token breakdown"),
      totalCost: t("Total cost"),
      cost: t("Cost"),
      compactHint: t("Summarizes earlier messages to free up space. Recent messages stay as they are."),
      compacting: t("Compacting…"),
      compact: t("Compact conversation"),
    },
  };
}

export function UiLanguage({ children }: { children: ReactNode }) {
  const t = useTranslation();
  const messages = useMemo(() => uiMessages(t), [t]);
  return <UiLocaleProvider messages={messages}>{children}</UiLocaleProvider>;
}
