// Settings' ways back to the welcome page (WIN-30, WIN-36), after T3 Code's About → Welcome page row and Projects →
// Import projects and their threads. Opening the page unmounts the workspace, so both save the composers' drafts
// first and stay put when that fails.
import { Button } from "@rokartur/ui/button";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { flushDrafts } from "./drafts";
import { useTranslation } from "./internationalization";
import { onboardingError } from "./onboarding-ipc";

/** Agent runs on one computer, so the import row names it as T3 Code names its local environment. */
export const THIS_COMPUTER = "This computer";

function useOpenWelcome(review: boolean) {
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
      setError(`Could not save your drafts (${onboardingError(failure)}). They are still in the composer; try again.`);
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
  title,
  description,
  review,
}: {
  readonly title: string;
  readonly description: string;
  readonly review: boolean;
}) {
  const t = useTranslation();
  const { open, busy, error } = useOpenWelcome(review);
  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-start justify-between gap-4">
        <div className="flex flex-col gap-0.5">
          <h2 className="text-sm font-medium">{title}</h2>
          <p className="text-sm text-secondary">{description}</p>
        </div>
        <Button size="sm" variant="secondary" aria-label={`Open: ${title}`} disabled={busy} onClick={() => void open()}>
          {t("Open")}
        </Button>
      </div>
      {error ? (
        <p role="alert" className="text-sm text-danger">
          {error}
        </p>
      ) : null}
    </div>
  );
}

/** Settings → About: opens the welcome page again (WIN-30). Agent has no phone app, so the row names none. */
export function WelcomePageSetting() {
  const t = useTranslation();
  return (
    <WelcomeSettingRow title={t("Welcome page")} description="See your agents and import projects." review={false} />
  );
}

/** Settings → Projects: opens the welcome page with every project found listed for review (WIN-36). */
export function ImportProjectsSetting() {
  const t = useTranslation();
  return <WelcomeSettingRow title={t("Import projects and their threads")} description={THIS_COMPUTER} review />;
}
