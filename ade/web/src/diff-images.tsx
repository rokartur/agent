import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { reviewImages } from "./ipc";

export function DiffImages({
  id,
  checkout,
  against,
  path,
  oldPath,
}: {
  id: string;
  checkout: string;
  against: string | null;
  path: string;
  oldPath?: string;
}) {
  const images = useQuery({
    queryKey: ["review-snapshot", id, "images", checkout, against, path, oldPath],
    queryFn: () => reviewImages(id, checkout, against, path, oldPath),
  });
  if (images.error) return <span role="alert">{String(images.error)}</span>;
  if (!images.data) return <span role="status">Loading images…</span>;
  return (
    <div role="group" aria-label={`Image comparison for ${path}`} className="grid w-full grid-cols-2 gap-3">
      <ImageSide label="Base" path={oldPath ?? path} src={images.data[0]} />
      <ImageSide label="Working tree" path={path} src={images.data[1]} />
    </div>
  );
}

function ImageSide({ label, path, src }: { label: string; path: string; src: string | null }) {
  const [unreadable, setUnreadable] = useState<string | null>(null);
  return (
    <figure className="min-w-0">
      <figcaption className="mb-1 text-xs">{label}</figcaption>
      {src && src !== unreadable ? (
        <img
          src={src}
          alt={`${label} version of ${path}`}
          onError={() => setUnreadable(src)}
          className="mx-auto max-h-56 max-w-full object-contain"
        />
      ) : (
        <p className="text-xs">{src ? "Cannot display this image" : "No image"}</p>
      )}
    </figure>
  );
}
