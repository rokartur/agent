// The limits of one message where a file is uploaded, after T3 Code's `useComposerAttachmentIntake.ts` at 3f4e5a2 and
// by the rules of `media.ts`: 100 files, 10 MB an image and 80 MB of images, 50 MB other files (2 GB locally and over Tailscale). Every file of the
// composer passes here, whichever way it came: picked, dropped, pasted, restored with a draft or a stashed prompt, and
// again when a failed upload is retried.
//
// `PromptInput` starts the uploads of a batch before it draws the batch, so the files of the message cannot be read
// from what is drawn: the ones let in are counted here, and what is drawn puts the count right after each render.
import type { Translate } from "./internationalization";
import { attachmentProblem, type Sized } from "./media";

/** A file of the message as the form draws it. */
type Drawn<F> = Sized & { file: F; state: "uploading" | "done" | "error" };

export function createAdmissions<F extends object>(large = false) {
  /** The files that count: let in, and still in the message. */
  let admitted = new Map<F, Sized>();
  /** Refused and not let in since. The form may draw one as uploading before it marks the upload as failed. */
  const refused = new WeakSet<F>();
  return {
    /**
     * Why `file` cannot join the files of the message, or null, and then it counts from now on. A file that was
     * refused or let in before is weighed again: that is a retry.
     */
    admit(file: F, sized: Sized, t?: Translate): string | null {
      admitted.delete(file);
      const problem = attachmentProblem(
        { name: sized.name, size: sized.size, type: sized.type },
        [...admitted.values()],
        large,
        t,
      );
      if (problem) {
        refused.add(file);
        return problem;
      }
      refused.delete(file);
      admitted.set(file, { name: sized.name, size: sized.size, type: sized.type });
      return null;
    },
    /**
     * The message holds `files` now. The ones that left no longer count; the ones that came back without an upload,
     * after a send that was refused, do; a failed upload does not.
     */
    sync(files: readonly Drawn<F>[]) {
      const next = new Map<F, Sized>();
      for (const entry of files) {
        if (entry.state === "error" || refused.has(entry.file)) continue;
        next.set(entry.file, admitted.get(entry.file) ?? { name: entry.name, size: entry.size, type: entry.type });
      }
      admitted = next;
    },
  };
}

export type Admissions<F extends object> = ReturnType<typeof createAdmissions<F>>;
