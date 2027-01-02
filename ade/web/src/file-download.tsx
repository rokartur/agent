import { Button } from "@rokartur/ui/button";
import { useState } from "react";
import { notify } from "./add-project-toasts";
import { Icon } from "./icon";
import { previewSave } from "./file-preview-ipc";
import { useTranslation, type Translate } from "./internationalization";
import { errorText } from "./project-sources-ipc";

/** A copy on this computer is usually done before a notice could be read. */
const NOTICE_MS = 300;
let downloads = 0;

/** Copy the original on disk to Downloads, never a partial browser buffer or unconfirmed editor draft. */
export async function downloadFile(session: string, path: string, t: Translate) {
  const id = `download:${++downloads}`;
  const timer = setTimeout(() => notify({ id, type: "loading", title: t("Downloading file…") }), NOTICE_MS);
  try {
    const name = (await previewSave(session, path)).split(/[\\/]/).at(-1)!;
    notify({ id, type: "success", title: t("Saved {name} to Downloads.", { name }) });
  } catch (error) {
    const description = errorText(error, t("Please try again."));
    notify({ id, type: "error", title: t("Could not download file"), description });
  } finally {
    clearTimeout(timer);
  }
}

export function useFileDownload(session: string) {
  const t = useTranslation();
  const [saving, setSaving] = useState(false);
  const save = async (path: string) => {
    if (saving) return;
    setSaving(true);
    await downloadFile(session, path, t);
    setSaving(false);
  };
  return { saving, save };
}

export function SaveFile({ session, path }: { session: string; path: string }) {
  const t = useTranslation();
  const download = useFileDownload(session);
  const label = download.saving ? t("Downloading file…") : t("Save file");
  return (
    <Button
      type="button"
      className="size-7 min-w-7 shrink-0 rounded-control p-0"
      size="sm"
      variant="ghost"
      title={label}
      aria-label={label}
      disabled={download.saving}
      onClick={() => void download.save(path)}
    >
      <Icon name="download" className="size-3.5" />
    </Button>
  );
}
