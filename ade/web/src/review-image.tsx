import { invoke } from "@tauri-apps/api/core";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "./internationalization";
import type { DiffScope } from "./review-ipc";

type Pair = { before: string | null; after: string | null };
export type Comparison = { id: string; scope: DiffScope; checkout: string | null; revision: number };

/** Git reports a renamed but unchanged image as neither binary nor a text diff. */
export function canCompare(file: { binary: boolean; path: string; hunks: readonly unknown[] }) {
  return (file.binary || !file.hunks.length) && /\.(?:png|jpe?g|gif|webp)$/i.test(file.path);
}

// Rendered only for expanded files mounted by the virtual list. Drop decoded payloads
// on unmount and invalidate even if Git again reports the same binary patch text.
export function ReviewImage({ comparison, path, oldPath }: { comparison: Comparison; path: string; oldPath?: string }) {
  const t = useTranslation();
  const { revision, ...params } = comparison;
  const query = useQuery({
    queryKey: ["review-image", params, path, oldPath, revision],
    queryFn: () => invoke<Pair>("review_image", { ...params, path, oldPath: oldPath ?? null }),
    gcTime: 0,
    retry: false,
    staleTime: Infinity,
  });
  if (query.isError)
    return (
      <p role="status" className="p-3 text-xs text-secondary">
        {String(query.error)}
      </p>
    );
  if (!query.data)
    return (
      <p role="status" className="p-3 text-xs">
        {t("Loading images…")}
      </p>
    );
  return (
    <section
      aria-label={t("Image comparison for {path}", { path })}
      className="grid grid-cols-2 gap-2 p-2 text-center text-xs"
    >
      <Side label={t("Before")} src={query.data.before} />
      <Side label={t("After")} src={query.data.after} />
    </section>
  );
}

function Side({ label, src }: { label: string; src: string | null }) {
  const t = useTranslation();
  const [failed, setFailed] = useState<string | null>(null);
  return (
    <figure className="min-w-0">
      <figcaption className="mb-1 text-secondary">{label}</figcaption>
      {!src ? (
        <span>{t("Not present")}</span>
      ) : failed === src ? (
        <span>{t("Cannot display this image")}</span>
      ) : (
        <img
          alt={label}
          src={src}
          onError={() => setFailed(src)}
          decoding="async"
          className="mx-auto max-h-80 max-w-full object-contain"
        />
      )}
    </figure>
  );
}
