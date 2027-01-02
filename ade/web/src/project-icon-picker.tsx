// A project's icon in Settings → Projects: the row that shows it, and the dialog that picks an icon, an emoji or a
// monogram. Adapted from T3 Code, apps/web/src/components/settings/ProjectIconPickerDialog.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useMutation } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { notify } from "./add-project-toasts";
import { DialogFooter } from "./dialog-footer";
import { IconFields, type IconMode } from "./icon-fields";
import { translate, useTranslation } from "./internationalization";
import { glyphIcon, monogramIcon, parseProjectIcon, type ProjectIcon } from "./project-icon";
import { SettingResetButton, SettingsRow } from "./settings-layout";
import { projectColor, projectMonogram, PROJECT_COLORS } from "./sidebar-model";
import { useSidebarPrefs } from "./sidebar-prefs";
import { ProjectMark } from "./sidebar-row";

const DEFAULT_GLYPH = "folder";

/** Persist a small static thumbnail only, independent of the source file and its metadata. */
async function thumbnail(file: File) {
  if (file.size > 2 * 1024 * 1024) throw new Error(translate("Choose an image up to 2 MB."));
  if (!/\.(?:png|jpe?g|webp|ico|gif)$/i.test(file.name))
    throw new Error(translate("Choose a PNG, JPEG, WebP, ICO or GIF image."));
  const src = URL.createObjectURL(file);
  try {
    const image = new Image();
    image.src = src;
    await image.decode().catch(() => {
      throw new Error(translate("This image could not be opened."));
    });
    const canvas = document.createElement("canvas");
    canvas.height = canvas.width = 64;
    const context = canvas.getContext("2d");
    if (!context) throw new Error(translate("Image preview is unavailable."));
    const scale = 64 / Math.max(image.naturalWidth, image.naturalHeight);
    const w = image.naturalWidth * scale,
      h = image.naturalHeight * scale;
    context.drawImage(image, (64 - w) / 2, (64 - h) / 2, w, h);
    return canvas.toDataURL("image/png");
  } finally {
    URL.revokeObjectURL(src);
  }
}

export function ProjectIconRow({ path, label }: { path: string; label: string }) {
  const t = useTranslation();
  const [prefs, setPref, views] = useSidebarPrefs();
  const input = useRef<HTMLInputElement>(null);
  const [picking, setPicking] = useState(false);
  const stored = prefs.projectIcons[path];
  const icon = parseProjectIcon(stored);
  const save = useMutation({
    mutationFn: async (choice: File | string | null) => {
      const icons = { ...prefs.projectIcons };
      if (choice === null) delete icons[path];
      else icons[path] = typeof choice === "string" ? choice : await thumbnail(choice);
      await setPref("projectIcons", icons);
    },
    onError: (error) =>
      notify({
        type: "error",
        title: t("Failed to update project icon"),
        description: t(error instanceof Error ? error.message : String(error)),
      }),
  });
  const busy = !views || save.isPending;
  const description = !icon
    ? t("Automatic")
    : icon.kind === "glyph"
      ? [icon.name, icon.color].filter(Boolean).join(" · ")
      : icon.kind === "monogram"
        ? `${icon.text} · ${icon.color}`
        : icon.kind === "emoji"
          ? icon.emoji
          : t("Image");
  return (
    <>
      <SettingsRow
        title={t("Project icon")}
        description={description}
        reset={
          stored && <SettingResetButton label={t("Reset project icon to default")} onReset={() => save.mutate(null)} />
        }
        control={
          <>
            <ProjectMark label={label} icon={stored} className="size-6!" />
            <Button
              size="sm"
              variant="secondary"
              aria-label={t("Choose a project icon")}
              disabled={busy}
              onClick={() => setPicking(true)}
            >
              {t("Choose icon")}
            </Button>
            <input
              hidden
              ref={input}
              type="file"
              aria-label={t("Choose a project icon file")}
              accept=".png,.jpg,.jpeg,.gif,.ico,.webp"
              onChange={(event) => {
                const file = event.target.files?.[0];
                event.target.value = "";
                if (file) save.mutate(file);
              }}
            />
            <Button
              size="sm"
              variant="secondary"
              aria-label={t("Choose a project icon file")}
              disabled={busy}
              onClick={() => input.current?.click()}
            >
              {t("Choose file")}
            </Button>
          </>
        }
      />
      {picking && (
        <ProjectIconDialog
          label={label}
          current={icon}
          onClose={() => setPicking(false)}
          onSave={(choice) => {
            save.mutate(choice);
            setPicking(false);
          }}
        />
      )}
    </>
  );
}

const modeOf = (icon: ProjectIcon | null): IconMode =>
  icon?.kind === "emoji" ? "emoji" : icon?.kind === "monogram" ? "monogram" : "icons";

function ProjectIconDialog({
  label,
  current,
  onSave,
  onClose,
}: {
  label: string;
  current: ProjectIcon | null;
  onSave: (icon: string) => void;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [mode, setMode] = useState(() => modeOf(current));
  const [glyph, setGlyph] = useState<string>(current?.kind === "glyph" ? current.name : DEFAULT_GLYPH);
  const [color, setColor] = useState(
    (current?.kind === "glyph" || current?.kind === "monogram") && current.color ? current.color : projectColor(label),
  );
  const [letters, setLetters] = useState(current?.kind === "monogram" ? current.text : projectMonogram(label));
  const [emoji, setEmoji] = useState(current?.kind === "emoji" ? current.emoji : "💻");
  const monogram = monogramIcon(letters, color);
  const icon = mode === "icons" ? glyphIcon(glyph, color) : mode === "emoji" ? emoji : monogram;
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup className="w-[min(100%-2rem,32rem)]">
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (icon) onSave(icon);
          }}
        >
          <DialogHeader title={t("Choose project icon")} description={t("Choose an icon, emoji, or monogram.")} />
          <DialogBody>
            <div className="flex flex-col gap-4">
              <div className="flex items-center gap-3 rounded-panel border border-border bg-surface-muted/40 p-3">
                <span className="grid size-11 shrink-0 place-items-center rounded-control border border-border bg-background">
                  <ProjectMark label={label} icon={icon} className={mode === "monogram" ? "size-8!" : "size-6!"} />
                </span>
                <div className="min-w-0">
                  <div className="truncate text-sm font-medium" dir="auto">
                    {label}
                  </div>
                  <div className="truncate text-xs text-muted">
                    {mode === "icons" ? glyph.replaceAll("-", " ") : mode === "emoji" ? t("Emoji") : t("Monogram")}
                  </div>
                </div>
              </div>
              <IconFields
                mode={mode}
                glyph={glyph}
                color={color}
                letters={letters}
                lettersValid={monogram !== null}
                onMode={setMode}
                onGlyph={setGlyph}
                onColor={(next) => setColor(PROJECT_COLORS.find((known) => known === next) ?? color)}
                onEmoji={setEmoji}
                onLetters={setLetters}
              />
            </div>
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={onClose}>
                {t("Cancel")}
              </Button>
              <Button type="submit" disabled={!icon}>
                {t("Save icon")}
              </Button>
            </DialogFooter>
          </DialogBody>
        </form>
      </DialogPopup>
    </Dialog>
  );
}
