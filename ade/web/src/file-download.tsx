import { Button } from "@rokartur/ui/button";
import { motionTokens } from "@rokartur/ui/motion";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useState } from "react";
import { Icon } from "./icon";
import { previewSave } from "./file-preview-ipc";
import { useTranslation } from "./internationalization";

/** Copy the original on disk to Downloads, never a partial browser buffer or unconfirmed editor draft. */
export function useFileDownload(session: string) {
  const t = useTranslation();
  const still = useReducedMotion();
  const [saving, setSaving] = useState(false);
  const [notice, setNotice] = useState<{ error: boolean; text: string }>();
  const save = async (path: string) => {
    if (saving) return;
    setSaving(true);
    setNotice(undefined);
    try {
      const file = await previewSave(session, path);
      const name = file.split(/[\\/]/).at(-1)!;
      setNotice({ error: false, text: t("Saved {name} to Downloads.", { name }) });
    } catch (error) {
      setNotice({ error: true, text: t("Could not save this file. {error}", { error: String(error) }) });
    } finally {
      setSaving(false);
    }
  };
  const message = (
    <AnimatePresence>
      {notice && (
        <motion.div
          role={notice.error ? "alert" : "status"}
          initial={{ opacity: 0, y: still ? 0 : 8 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, transition: { duration: motionTokens.duration.exit } }}
          transition={motionTokens.spring.smooth}
          className="panel absolute right-2 bottom-2 z-20 flex max-w-[min(22rem,90%)] items-start gap-1 text-xs"
        >
          <span
            className={"min-w-0 flex-1 px-1 py-1 break-words " + (notice.error ? "text-danger" : "text-foreground")}
          >
            {notice.text}
          </span>
          <Button
            size="icon-xs"
            variant="ghost"
            aria-label={t("Dismiss download message")}
            onClick={() => setNotice(undefined)}
          >
            <Icon name="close" className="size-3.5" />
          </Button>
        </motion.div>
      )}
    </AnimatePresence>
  );
  return { saving, save, message };
}

export function SaveFile({ session, path }: { session: string; path: string }) {
  const t = useTranslation();
  const download = useFileDownload(session);
  const label = download.saving ? t("Preparing file…") : t("Save file");
  return (
    <>
      <Button
        type="button"
        className="shrink-0"
        size="icon-xs"
        variant="ghost"
        title={label}
        aria-label={label}
        disabled={download.saving}
        onClick={() => void download.save(path)}
      >
        <Icon name="arrow-down" className="size-3.5" />
      </Button>
      {download.message}
    </>
  );
}
