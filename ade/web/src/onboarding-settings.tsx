// Settings' ways back to the welcome page (WIN-30, WIN-36), after T3 Code's About → Welcome page row and Projects →
// Import projects and their threads. Opening the page unmounts the workspace, so both save the composers' drafts
// first and stay put when that fails.
import { Button } from "@rokartur/ui/button";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { flushDrafts } from "./drafts";
import { useTranslation } from "./internationalization";
import { onboardingError } from "./onboarding-ipc";
import { SettingsRow } from "./settings-layout";

function useOpenWelcome(review: boolean) {
  const t = useTranslation();
  const navigate = useNavigate();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const open = async () => {
    setBusy(true);
    setError("");
    try {
      await flushDrafts();
    } catch (failure) {
      setBusy(false);
      setError(
        t("Could not save your drafts ({error}). They are still in the composer; try again.", {
          error: onboardingError(failure),
        }),
      );
      return;
    }
    try {
      await navigate({ to: "/welcome", search: review ? { review: true } : {} });
    } finally {
      setBusy(false);
    }
  };
  return { open, busy, error };
}

function WelcomeSettingRow({
  id,
  title,
  description,
  review,
}: {
  readonly id: string;
  readonly title: string;
  readonly description: string;
  readonly review: boolean;
}) {
  const t = useTranslation();
  const { open, busy, error } = useOpenWelcome(review);
  return (
    <SettingsRow
      id={id}
      title={title}
      description={description}
      status={
        error ? (
          <span role="alert" className="text-danger">
            {error}
          </span>
        ) : undefined
      }
      control={
        <Button
          size="sm"
          variant="secondary"
          aria-label={t("Open: {title}", { title })}
          disabled={busy}
          onClick={() => void open()}
        >
          {t("Open")}
        </Button>
      }
    />
  );
}

/** Settings → About: opens the welcome page again (WIN-30). Agent has no phone app, so the row names none. */
export function WelcomePageSetting() {
  const t = useTranslation();
  return (
    <WelcomeSettingRow
      id="welcome-page"
      title={t("Welcome page")}
      description={t("See your agents and import projects.")}
      review={false}
    />
  );
}

/** Settings → Projects: opens the welcome page with every project found listed for review (WIN-36). */
export function ImportProjectsSetting() {
  const t = useTranslation();
  return (
    <WelcomeSettingRow
      id="import-projects"
      title={t("Import projects and their threads")}
      description={t("This computer")}
      review
    />
  );
}
