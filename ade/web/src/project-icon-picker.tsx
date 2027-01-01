import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useMutation } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { useSidebarPrefs } from "./sidebar-prefs";
import { ProjectMark } from "./sidebar-row";
import { projectGlyphs } from "./project-glyphs";

const segments = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/** Persist a small static thumbnail only, independent of the source file and its metadata. */
async function thumbnail(file: File) {
  if (file.size > 2 * 1024 * 1024) throw new Error("Choose an image up to 2 MB.");
  if (!/\.(?:png|jpe?g|webp|ico|gif)$/i.test(file.name)) throw new Error("Choose a PNG, JPEG, WebP, ICO or GIF image.");
  const src = URL.createObjectURL(file);
  try {
    const image = new Image();
    image.src = src;
    await image.decode().catch(() => {
      throw new Error("This image could not be opened.");
    });
    const canvas = document.createElement("canvas");
    canvas.height = canvas.width = 64;
    const context = canvas.getContext("2d");
    if (!context) throw new Error("Image preview is unavailable.");
    const scale = 64 / Math.max(image.naturalWidth, image.naturalHeight);
    const w = image.naturalWidth * scale,
      h = image.naturalHeight * scale;
    context.drawImage(image, (64 - w) / 2, (64 - h) / 2, w, h);
    return canvas.toDataURL("image/png");
  } finally {
    URL.revokeObjectURL(src);
  }
}

export function ProjectIconPicker({ path, label }: { path: string; label: string }) {
  const t = useTranslation();
  const [prefs, setPref, views] = useSidebarPrefs();
  const input = useRef<HTMLInputElement>(null);
  const [emoji, setEmoji] = useState("");
  const icon = prefs.projectIcons[path];
  const save = useMutation({
    mutationFn: async (choice: File | string | null) => {
      const icons = { ...prefs.projectIcons };
      if (choice === null) delete icons[path];
      else icons[path] = typeof choice === "string" ? choice : await thumbnail(choice);
      await setPref("projectIcons", icons);
    },
  });
  const symbol = emoji.trim();
  const valid =
    [...segments.segment(symbol)].length === 1 &&
    /\p{Extended_Pictographic}|\p{Regional_Indicator}|\u20e3/u.test(symbol);
  return (
    <details className="text-sm" data-testid="project-icon-picker">
      <summary className="cursor-pointer">
        <span className="inline-flex items-center gap-2 align-middle">
          <ProjectMark label={label} icon={icon} /> {t("Project icon")}
        </span>
      </summary>
      <fieldset disabled={!views || save.isPending} className="mt-2 flex flex-col gap-2">
        <div className="flex flex-wrap gap-1">
          {projectGlyphs.map((name) => (
            <button
              type="button"
              key={name}
              aria-label={`Use ${name} icon`}
              aria-pressed={icon === "iconly:" + name}
              className="grid size-control-md place-items-center rounded-control text-secondary press hover:bg-hover hover:text-foreground aria-pressed:bg-selected aria-pressed:text-foreground"
              onClick={() => save.mutate("iconly:" + name)}
            >
              <Icon name={name} className="size-4" />
            </button>
          ))}
        </div>
        <div className="flex items-end gap-2">
          <Input
            label="Emoji"
            value={emoji}
            onChange={(event) => setEmoji(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                event.preventDefault();
                if (valid) save.mutate(symbol);
              }
            }}
          />
          <Button type="button" variant="secondary" disabled={!valid} onClick={() => save.mutate(symbol)}>
            Use emoji
          </Button>
        </div>
        <div className="flex flex-wrap gap-2">
          <input
            hidden
            ref={input}
            type="file"
            aria-label="Project icon file"
            accept=".png,.jpg,.jpeg,.gif,.ico,.webp"
            onChange={(e) => {
              const file = e.target.files?.[0];
              e.target.value = "";
              if (file) save.mutate(file);
            }}
          />
          <Button type="button" variant="secondary" onClick={() => input.current?.click()}>
            {t("Choose file")}
          </Button>
          <Button type="button" variant="ghost" disabled={!icon} onClick={() => save.mutate(null)}>
            Use monogram
          </Button>
        </div>
        {save.isError && (
          <p role="alert" className="text-danger">
            {String(save.error)}
          </p>
        )}
      </fieldset>
    </details>
  );
}
