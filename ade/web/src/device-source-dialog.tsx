// "Machine over SSH" of Settings → Devices: a name, a destination and under SSH options a key file and a port.
// Adapted from T3 Code, apps/web/src/components/settings/DeviceHostEditor.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { useState } from "react";
import { deviceHostSave, deviceHostTest, type HostSource, type HostTest } from "./device-ipc";
import { sshDraftError } from "./device-model";
import { DialogFooter } from "./dialog-footer";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

export function DeviceSourceDialog({
  source,
  onClose,
}: {
  /** The source being edited, or null for a new one. */
  source: HostSource | null;
  onClose: (saved: boolean) => void;
}) {
  const t = useTranslation();
  const [draft, setDraft] = useState({
    label: source?.label ?? "",
    target: source?.target ?? "",
    port: source?.port ? String(source.port) : "",
    identity: source?.identity_file ?? "",
  });
  const [test, setTest] = useState<HostTest | null>(null);
  const [busy, setBusy] = useState<"testing" | "saving" | null>(null);
  const [error, setError] = useState("");
  const problem = sshDraftError(draft);
  const edit = (field: keyof typeof draft) => (event: { target: { value: string } }) => {
    setDraft({ ...draft, [field]: event.target.value });
    // A changed field needs a new test.
    setTest(null);
    setError("");
  };
  const run = async (kind: "testing" | "saving", work: () => Promise<void>) => {
    setBusy(kind);
    setError("");
    try {
      await work();
    } catch (failure) {
      setError(String(failure));
    }
    setBusy(null);
  };
  const check = () =>
    run("testing", async () =>
      setTest(
        await deviceHostTest({
          kind: "ssh",
          id: source?.id ?? "",
          label: draft.label.trim(),
          target: draft.target.trim(),
          port: draft.port.trim() ? Number(draft.port) : null,
          identity_file: draft.identity.trim() || null,
        }),
      ),
    );
  const save = (ticket: string) =>
    run("saving", async () => {
      await deviceHostSave(ticket);
      onClose(true);
    });
  const summary = () => {
    if (busy === "testing") return t("Testing connection");
    if (problem && draft.target) return t(problem);
    if (!test) return t("Check access before saving");
    return test.ok ? t("Connection checks passed") : (test.error ?? t("Failed"));
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose(false)}>
      <DialogPopup className="w-[32rem] max-w-[94vw]">
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (test?.ticket) void save(test.ticket);
          }}
        >
          <DialogHeader
            title={source ? t("Edit device host") : t("Add device host")}
            description={t(
              "SSH from this computer must log in without a prompt. Nothing is installed there: its Xcode and Android SDK do the work.",
            )}
          />
          <DialogBody>
            <div className="grid gap-4">
              <Input
                label={t("Name")}
                autoFocus
                placeholder="Mac mini"
                value={draft.label}
                disabled={busy !== null}
                onChange={edit("label")}
              />
              <Input
                label={t("SSH target")}
                placeholder={t("user@host or SSH alias")}
                spellCheck={false}
                value={draft.target}
                disabled={busy !== null}
                onChange={edit("target")}
              />
              <details open={!!source?.port || !!source?.identity_file || undefined} className="text-sm">
                <summary className="cursor-pointer text-muted">{t("SSH options")}</summary>
                <div className="mt-3 grid grid-cols-[minmax(0,1fr)_7rem] gap-3">
                  <Input
                    label={t("Identity file")}
                    placeholder={t("SSH config default")}
                    spellCheck={false}
                    value={draft.identity}
                    disabled={busy !== null}
                    onChange={edit("identity")}
                  />
                  <Input
                    label={t("Port")}
                    placeholder={t("Default")}
                    inputMode="numeric"
                    value={draft.port}
                    disabled={busy !== null}
                    onChange={edit("port")}
                  />
                </div>
              </details>
              <div className="rounded-control border border-border/60">
                <div className="flex items-center justify-between gap-3 px-3 py-2.5">
                  <p role="status" className="min-w-0 text-xs break-words text-muted">
                    {summary()}
                  </p>
                  <Button
                    type="button"
                    size="sm"
                    variant="secondary"
                    loading={busy === "testing"}
                    disabled={!!problem || busy !== null}
                    onClick={() => void check()}
                  >
                    {t("Test connection")}
                  </Button>
                </div>
                {test && (
                  <ul
                    aria-label={t("Connection checks")}
                    className="divide-y divide-border/40 border-t border-border/60 text-xs"
                  >
                    {test.checks.map((entry) => (
                      <li key={entry.name} className="flex items-start gap-1.5 px-3 py-2">
                        <Icon
                          name={entry.ok ? "check" : "close"}
                          className={`mt-0.5 size-3 ${entry.ok ? "text-success" : "text-danger"}`}
                        />
                        <span className="min-w-0 break-words">
                          <span className="font-medium">{entry.name}</span>{" "}
                          <span className="text-muted">{entry.detail}</span>
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
              {error && (
                <p role="alert" className="text-xs break-words text-danger">
                  {error}
                </p>
              )}
            </div>
            <DialogFooter>
              <Button type="button" variant="ghost" disabled={busy !== null} onClick={() => onClose(false)}>
                {t("Cancel")}
              </Button>
              <Button type="submit" loading={busy === "saving"} disabled={!test?.ticket || busy !== null}>
                {t("Save host")}
              </Button>
            </DialogFooter>
          </DialogBody>
        </form>
      </DialogPopup>
    </Dialog>
  );
}
