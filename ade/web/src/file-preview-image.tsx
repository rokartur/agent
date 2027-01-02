import { useEffect, useState, type ReactNode } from "react";
import { mimeOf } from "./file-preview-kind";
import { useTranslation } from "./internationalization";

/** Keep an SVG in an opaque origin, including when a user opens an image URL directly.
 * Files and archive entries use the same inert image element. */
export function useMediaUrl(bytes: Uint8Array | undefined, mime: string) {
  const [source, setSource] = useState<{ bytes: Uint8Array; mime: string; url: string | null }>();
  useEffect(() => {
    if (!bytes) return setSource(undefined);
    const blob = new Blob([bytes as BlobPart], { type: mime });
    if (mime === "image/svg+xml") {
      const reader = new FileReader();
      reader.onload = () => setSource({ bytes, mime, url: typeof reader.result === "string" ? reader.result : null });
      reader.onerror = () => setSource({ bytes, mime, url: null });
      reader.readAsDataURL(blob);
      return () => {
        reader.onload = reader.onerror = null;
        reader.abort();
      };
    }
    const url = URL.createObjectURL(blob);
    setSource({ bytes, mime, url });
    return () => URL.revokeObjectURL(url);
  }, [bytes, mime]);
  return source && source.bytes === bytes && source.mime === mime ? source.url : undefined;
}

export function PreviewImage({ name, bytes, fallback }: { name: string; bytes: Uint8Array; fallback?: ReactNode }) {
  const t = useTranslation();
  const url = useMediaUrl(bytes, mimeOf(name));
  const [failed, setFailed] = useState<Uint8Array>();
  if (url === undefined)
    return (
      <p role="status" className="p-4 text-sm text-secondary">
        {t("Loading…")}
      </p>
    );
  if (url === null || failed === bytes)
    return (
      <>
        <p role="alert" className="p-4 text-sm text-danger">
          {t("This image cannot be displayed. Check the file or open it in another app.")}
        </p>
        {fallback}
      </>
    );
  return (
    <div
      data-file-preview="image"
      className="grid min-h-0 flex-1 place-items-center overflow-auto bg-[repeating-conic-gradient(var(--color-surface-muted)_0_25%,transparent_0_50%)] bg-[length:16px_16px] p-2"
    >
      <img
        className="max-h-full max-w-full object-contain"
        src={url}
        alt={name}
        referrerPolicy="no-referrer"
        onError={() => setFailed(bytes)}
      />
    </div>
  );
}
