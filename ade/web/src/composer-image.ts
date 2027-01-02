import { msg, translate } from "./internationalization";
import { mimeFor } from "./media";

const MAX_EDGE = 2_000;

/** Keep the original file for previews, retries and downloads. Never flatten an animated GIF. */
export async function resizeForPrompt(file: File): Promise<File> {
  const type = mimeFor(file.name, file.type);
  if (typeof createImageBitmap !== "function" || !["image/png", "image/jpeg", "image/webp"].includes(type)) return file;
  const image = await createImageBitmap(file).catch(() => null);
  if (!image) return file;
  try {
    const scale = MAX_EDGE / Math.max(image.width, image.height);
    if (scale >= 1) return file;
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(image.width * scale));
    canvas.height = Math.max(1, Math.round(image.height * scale));
    const context = canvas.getContext("2d");
    if (!context) throw new Error(msg("Cannot resize the image. Turn off image resizing to send the original."));
    context.imageSmoothingQuality = "high";
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    const resized = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, type, 0.92));
    if (!resized || resized.type !== type) return file;
    return new File([resized], file.name, { type, lastModified: file.lastModified });
  } finally {
    image.close();
  }
}

// A batch of photos shares a single decoding slot so each worker can release its pixel buffers before the next.
let previous = Promise.resolve();
export async function prepareForPrompt(file: File, resize: boolean): Promise<File> {
  if (!/\.hei[cf]$/i.test(file.name) && !/^image\/hei[cf](-sequence)?$/i.test(file.type))
    return resize ? resizeForPrompt(file) : file;
  const result = previous.then(() => jpeg(file, resize));
  previous = result.then(
    () => {},
    () => {},
  );
  return result;
}

async function jpeg(file: File, resize: boolean) {
  const failed = new Error(
    translate("Cannot convert {name} from HEIC or HEIF. Attach a JPEG instead.", { name: file.name }),
  );
  const worker = new Worker(new URL("./heif-worker.ts", import.meta.url), { type: "module" });
  let timer: number | undefined;
  try {
    const blob = await new Promise<Blob>((resolve, reject) => {
      timer = window.setTimeout(() => reject(failed), 60000);
      worker.onerror = worker.onmessageerror = () => reject(failed);
      worker.onmessage = ({ data }) =>
        data instanceof Blob && data.type === "image/jpeg" && data.size ? resolve(data) : reject(failed);
      worker.postMessage({ file, maxEdge: resize ? MAX_EDGE : 0 });
    });
    return new File([blob], (file.name.replace(/\.hei[cf]$/i, "") || "photo") + ".jpg", {
      type: "image/jpeg",
      lastModified: file.lastModified,
    });
  } finally {
    window.clearTimeout(timer);
    worker.terminate();
  }
}
