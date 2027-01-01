// Settings → Browser → Browser profiles → Add profile → Import from: the wizard that copies another browser's cookies
// into a profile of Agent's. It says what is in the way, asks which profile the cookies come from and where they go,
// and nothing is read before the user says Import (browser-import.ts, ade/host/src/browser/import.rs).
// The steps and most of the words are T3 Code's, apps/web/src/components/settings/BrowserImportWizard.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { RadioCardsRoot, type RadioCardOption } from "@rokartur/ui/radio-cards";
import { useEffect, useState, type ReactNode } from "react";
import type { BrowserImportSource_Serialize as BrowserImportSource } from "./bindings";
import {
  failureText,
  importCookies,
  isOfTarget,
  isRetryable,
  NEW_PROFILE,
  profileOf,
  stepFor,
  type ImportStep,
} from "./browser-import";
import { browserImportSources } from "./browser-ipc";
import {
  DEFAULT_PROFILE_ID,
  isBuiltInProfile,
  keptProfiles,
  PROFILE_MAX_COUNT,
  useBrowserPreferences,
} from "./browser-prefs";
import { Icon } from "./icon";
import { useLocale, useTranslation } from "./internationalization";
import { mediaOpenPrivacy } from "./media-ipc";

/** How often the wizard looks whether the user has given Full Disk Access. */
const ACCESS_CHECK_MS = 1500;
/** How many skipped sites are named; the rest are counted. */
const NAMED_SITES = 3;

/** One step: its title and what it says, what it holds and its buttons. */
function Step({
  title,
  description,
  children,
  actions,
}: {
  title: string;
  description: string;
  children?: ReactNode;
  actions?: ReactNode;
}) {
  return (
    <>
      <DialogHeader title={title} description={description} />
      <DialogBody>
        <div className="flex flex-col gap-4">
          {children}
          {actions && <div className="flex justify-end gap-2 pt-1">{actions}</div>}
        </div>
      </DialogBody>
    </>
  );
}

function Waiting() {
  return <Icon name="loader-circle" className="size-5 animate-spin text-secondary motion-reduce:animate-none" />;
}

function FullDiskAccessStep({
  source,
  checked,
  onClose,
  onGranted,
}: {
  source: BrowserImportSource;
  checked: boolean;
  onClose: () => void;
  onGranted: () => void;
}) {
  const t = useTranslation();
  const [granted, setGranted] = useState(false);
  const [notOpened, setNotOpened] = useState(false);
  // The user turns it on in another app, so the wizard looks for itself until it is.
  useEffect(() => {
    if (granted) return;
    const timer = setInterval(() => {
      void browserImportSources(source.id).then(
        ({ sources }) => setGranted(sources[0]?.unavailable === null),
        () => undefined,
      );
    }, ACCESS_CHECK_MS);
    return () => clearInterval(timer);
  }, [granted, source.id]);
  return (
    <Step
      title={t("Let Agent read {browser}’s cookies", { browser: source.name })}
      description={t(
        "To import cookies from {browser}, Agent needs Full Disk Access. Turn it on in System Settings, then come back to finish the import. You can revoke it again once the import is done.",
        { browser: source.name },
      )}
      actions={
        <>
          <Button type="button" variant="ghost" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button type="button" disabled={!granted} onClick={onGranted}>
            {t("Continue")}
          </Button>
        </>
      }
    >
      <div className="flex items-center justify-between gap-3 rounded-panel border border-border-subtle px-3 py-2.5">
        <span className="min-w-0">
          <span className="block text-sm font-medium">{t("Full Disk Access")}</span>
          <span className="block text-xs text-secondary">
            {t("Read {browser}'s cookies for this import.", { browser: source.name })}
          </span>
        </span>
        {granted ? (
          <span role="status" className="flex items-center gap-1.5 text-sm text-secondary">
            <Icon name="check" className="size-4 text-success glow" />
            {t("Allowed")}
          </span>
        ) : (
          <Button
            type="button"
            variant="secondary"
            size="sm"
            onClick={() => {
              setNotOpened(false);
              void mediaOpenPrivacy("full_disk_access").catch(() => setNotOpened(true));
            }}
          >
            {t("Allow")}
          </Button>
        )}
      </div>
      {!granted && (
        <p role="status" className="text-xs text-secondary">
          {notOpened
            ? t("Could not open System Settings. Try Allow again.")
            : checked
              ? t("Access is still required. Quit and reopen Agent if you just allowed it, then retry the import.")
              : t("If access doesn't update after you allow it, quit and reopen Agent, then retry the import.")}
        </p>
      )}
    </Step>
  );
}

function ConfigureStep({
  source,
  directory,
  onDirectory,
  target,
  onTarget,
  onClose,
  onImport,
}: {
  source: BrowserImportSource;
  directory: string;
  onDirectory: (directory: string) => void;
  target: string;
  onTarget: (target: string) => void;
  onClose: () => void;
  onImport: () => void;
}) {
  const { translate: t, formattingLocale } = useLocale();
  const preferences = useBrowserPreferences();
  const full = preferences.profiles.length >= PROFILE_MAX_COUNT;
  const from = source.profiles.map(({ directory: value, name: label, cookies }): RadioCardOption => ({
    value,
    label,
    description:
      cookies === null
        ? undefined
        : t("Cookies: {count}", { count: new Intl.NumberFormat(formattingLocale).format(cookies) }),
  }));
  const into: RadioCardOption[] = [
    {
      value: NEW_PROFILE,
      label: t("New profile"),
      description: t("Created for these cookies"),
      disabled: full,
      disabledReason: t("You’ve reached the profile limit"),
    },
    ...keptProfiles(preferences).map(({ id, name }) => ({
      value: id,
      label: isBuiltInProfile(id) ? t(name) : name,
      description: t("Existing profile"),
    })),
  ];
  const chosen = into.some((option) => option.value === target && !option.disabled);
  return (
    <Step
      title={t("Import from {browser}", { browser: source.name })}
      description={t("Choose which cookies to import.")}
      actions={
        <>
          <Button type="button" variant="ghost" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button type="button" disabled={!chosen} onClick={onImport}>
            {t("Import")}
          </Button>
        </>
      }
    >
      <div className="grid gap-4 sm:grid-cols-2">
        {[
          { title: t("From"), options: from, value: directory, onChange: onDirectory },
          { title: t("Into"), options: into, value: target, onChange: onTarget },
        ].map(({ title, options, value, onChange }) => (
          <section key={title} className="flex min-w-0 flex-col gap-2">
            <p className="text-xs font-medium text-secondary">{title}</p>
            <RadioCardsRoot
              aria-label={title}
              layout="list"
              options={options}
              value={value}
              onValueChange={onChange}
              className="max-h-72 overflow-y-auto"
            />
          </section>
        ))}
      </div>
    </Step>
  );
}

function DoneStep({ step, onClose }: { step: Extract<ImportStep, { step: "done" }>; onClose: () => void }) {
  const { translate: t, formattingLocale } = useLocale();
  const { imported, skipped, skippedDomains, profile } = step;
  const number = (value: number) => new Intl.NumberFormat(formattingLocale).format(value);
  const added = skipped
    ? t("Added to {profile}. Skipped: {count}.", { profile, count: number(skipped) })
    : t("Added to {profile}.", { profile });
  const none = skipped
    ? t("No cookies were imported. Skipped: {count}.", { count: number(skipped) })
    : t("There were no cookies to import.");
  const named = skippedDomains.slice(0, NAMED_SITES).join(", ");
  const more = skippedDomains.length - NAMED_SITES;
  return (
    <Step
      title={imported ? t("Cookies imported: {count}", { count: number(imported) }) : t("No cookies imported")}
      description={imported ? added : none}
      actions={
        <Button type="button" onClick={onClose}>
          {t("Done")}
        </Button>
      }
    >
      {skippedDomains.length > 0 && (
        <div className="rounded-panel border border-border-subtle px-3 py-2.5">
          <p className="text-xs font-medium text-secondary">{t("Skipped")}</p>
          <p className="mt-1 text-sm break-words">
            {more > 0 ? t("{sites} and {count} more", { sites: named, count: number(more) }) : named}
          </p>
          <p className="mt-1 text-xs text-secondary">
            {t(
              "Cookies that work only inside another site or a container, or that can't be read, stay in the browser.",
            )}
          </p>
        </div>
      )}
    </Step>
  );
}

/** Imports cookies from the browser `initial`, as the menu found it. */
export function BrowserImportWizard({ initial, onClose }: { initial: BrowserImportSource; onClose: () => void }) {
  const t = useTranslation();
  const full = useBrowserPreferences().profiles.length >= PROFILE_MAX_COUNT;
  const [source, setSource] = useState(initial);
  const [step, setStep] = useState(() => stepFor(initial));
  const [directory, setDirectory] = useState(() => profileOf(initial, ""));
  const [target, setTarget] = useState(full ? DEFAULT_PROFILE_ID : NEW_PROFILE);

  const recheck = async () => {
    setStep({ step: "checking" });
    try {
      const { sources } = await browserImportSources(source.id);
      const found = sources[0];
      if (found) {
        setSource(found);
        setDirectory((chosen) => profileOf(found, chosen));
      }
      setStep(stepFor(found, true));
    } catch {
      setStep({ step: "blocked", reason: "readFailed" });
    }
  };
  const run = async () => {
    setStep({ step: "importing" });
    setStep(await importCookies(source, directory, target));
  };

  const cancel = (
    <Button type="button" variant="ghost" onClick={onClose}>
      {t("Cancel")}
    </Button>
  );
  const content = () => {
    switch (step.step) {
      case "quit":
        return (
          <Step
            title={t("Quit {browser} to import", { browser: source.name })}
            description={t("{browser} is open, so its cookies can’t be read yet. Quit it, then continue.", {
              browser: source.name,
            })}
            actions={
              <>
                {cancel}
                <Button type="button" onClick={() => void recheck()}>
                  {t("I’ve quit it")}
                </Button>
              </>
            }
          />
        );
      case "fullDiskAccess":
        return (
          <FullDiskAccessStep
            source={source}
            checked={step.checked}
            onClose={onClose}
            onGranted={() => void recheck()}
          />
        );
      case "configure":
        return (
          <ConfigureStep
            source={source}
            directory={directory}
            onDirectory={setDirectory}
            target={target}
            onTarget={setTarget}
            onClose={onClose}
            onImport={() => void run()}
          />
        );
      case "checking":
        return (
          <Step title={t("Checking {browser}", { browser: source.name })} description={t("This may take a moment.")}>
            <Waiting />
          </Step>
        );
      case "importing":
        return (
          <Step title={t("Importing cookies")} description={t("This may take a moment.")}>
            <Waiting />
          </Step>
        );
      case "done":
        return <DoneStep step={step} onClose={onClose} />;
      case "blocked":
      case "refused":
        return (
          <Step
            title={t("Couldn’t import from {browser}", { browser: source.name })}
            description={step.step === "refused" ? step.message : t(failureText(step.reason))}
            actions={
              <>
                <Button type="button" variant="ghost" onClick={onClose}>
                  {t("Close")}
                </Button>
                {step.step === "blocked" && isRetryable(step.reason) && (
                  <Button type="button" onClick={() => void run()}>
                    {t("Try again")}
                  </Button>
                )}
                {step.step === "blocked" && isOfTarget(step.reason) && (
                  <Button type="button" onClick={() => setStep({ step: "configure" })}>
                    {t("Go back")}
                  </Button>
                )}
              </>
            }
          />
        );
    }
  };
  return (
    // The import cannot be called back once it runs, so the wizard stays to say how it ended.
    <Dialog open onOpenChange={(open) => !open && step.step !== "importing" && onClose()}>
      <DialogPopup size="lg">{content()}</DialogPopup>
    </Dialog>
  );
}
