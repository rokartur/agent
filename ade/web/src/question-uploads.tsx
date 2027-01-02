import { Button } from "@rokartur/ui/button";
import { Attachment, AttachmentAction, AttachmentContent, AttachmentMedia } from "@rokartur/ui/prompt-input";
import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState, type ClipboardEvent, type DragEvent } from "react";
import { hasFiles, sortDropped } from "./file-drop";
import { Icon, ToolbarGlyph } from "./icon";
import { msg, useTranslation } from "./internationalization";
import { unconfirmedAttachmentAnswer, type Reply } from "./question";
import { questionDrafts, type Address } from "./question-drafts";
import {
  clipboardFiles,
  fileProblem,
  hidesFiles,
  isAnswerImage,
  uploadAnswerFile,
  type AnswerFilePolicy,
  type AnswerOffset,
  type QuestionAttachment,
} from "./question-files";

const unavailable = msg("This agent cannot receive files with an answer. You can still answer without files.");
const interrupted = msg("The upload did not finish. Check your connection and upload again.");
const unsupported = msg("Private answers accept only images and UTF-8 text.");
const discard = msg("The agent did not confirm removal. The file is excluded from your answer.");

function requestId(address?: Address): string | null {
  if (!address) return null;
  try {
    const request: unknown = JSON.parse(address.requestKey);
    return typeof request === "string" && request.length ? request : null;
  } catch {
    return null;
  }
}

async function privateText(file: File) {
  try {
    return !new TextDecoder("utf-8", { fatal: true }).decode(await file.arrayBuffer()).includes("\0");
  } catch {
    return false;
  }
}

/**
 * One serial upload queue per form. No file goes through the normal prompt upload or the draft store on disk.
 * The id identifies the local row, the ticket identifies a specific agent connection's copy of that file.
 */
export function useQuestionUploads({
  address,
  policy,
  initial,
  edit,
  busy,
}: {
  address?: Address;
  policy: AnswerFilePolicy | null;
  initial?: QuestionAttachment[];
  edit: () => void;
  busy: boolean;
}) {
  const t = useTranslation();
  const request = policy && requestId(address);
  const owner = address?.owner;
  const [files, setFiles] = useState<QuestionAttachment[]>(initial ?? []);
  const current = useRef(files);
  const [notice, setNotice] = useState("");
  const alive = useRef(false);
  const pending = useRef(new Set<string>());
  const queue = useRef(Promise.resolve());
  const restore = useCallback((saved: QuestionAttachment[] = []) => {
    current.current = saved;
    setFiles(saved);
  }, []);
  useEffect(() => {
    alive.current = true;
    const jobs = pending.current;
    return () => {
      alive.current = false;
      if (address && jobs.size) questionDrafts.interrupt(address, jobs);
      jobs.clear();
    };
  }, [address]);

  const change = (next: QuestionAttachment[]) => {
    if (!alive.current) return;
    edit();
    restore(next);
  };
  const command = <T,>(action: object): Promise<T> => {
    if (!owner || !request) return Promise.reject(new Error(unavailable));
    return invoke<T>("question_file", { id: owner, request, action });
  };
  const dropTicket = async (ticket: string) => {
    try {
      const { removed } = await command<{ removed: boolean }>({ operation: "remove", ticket });
      if (!removed && alive.current) setNotice(discard);
    } catch {
      if (alive.current) setNotice(discard);
    }
  };
  const remove = (item: QuestionAttachment) => {
    if (busy) return;
    setNotice("");
    const inFlight = pending.current.delete(item.id);
    change(current.current.filter((row) => row.id !== item.id));
    // An in-flight job removes its ticket after its current write finishes.
    if (!inFlight && item.ticket) void dropTicket(item.ticket);
  };
  const upload = (item: QuestionAttachment) => {
    const { id, file, question } = item;
    pending.current.add(id);
    const active = () =>
      alive.current &&
      pending.current.has(id) &&
      current.current.some((row) => row.id === id && row.state === "uploading");
    const update = (patch: Partial<QuestionAttachment>) => {
      if (active()) change(current.current.map((row) => (row.id === id ? { ...row, ...patch } : row)));
    };
    queue.current = queue.current.then(async () => {
      let accepted: string | undefined;
      try {
        if (!active()) return;
        if (policy?.private && !isAnswerImage(file) && !(await privateText(file))) {
          update({ state: "error", error: unsupported });
          return;
        }
        const ticket = await uploadAnswerFile(
          file,
          (chunk) => command<AnswerOffset>({ operation: "upload", ...chunk }),
          (ticket, progress) => {
            accepted = ticket;
            update({ ticket, progress });
          },
          active,
        );
        if (active()) {
          update({ state: "done", ticket, progress: 100 });
          accepted = undefined;
        }
      } catch {
        // A remote error may contain a private path or echo part of an answer.
        if (active())
          change(
            current.current.map((row) =>
              row.id === id ? { id, file, question, state: "error", error: interrupted } : row,
            ),
          );
      } finally {
        pending.current.delete(id);
        if (accepted) await dropTicket(accepted);
      }
    });
  };
  const retry = (item: QuestionAttachment) => {
    if (busy || !owner || !request) return;
    setNotice("");
    const next: QuestionAttachment = {
      id: crypto.randomUUID(),
      file: item.file,
      question: item.question,
      state: "uploading",
      progress: 0,
    };
    change(current.current.map((row) => (row.id === item.id ? next : row)));
    if (item.ticket) void dropTicket(item.ticket);
    upload(next);
  };
  const add = (question: number, input: Iterable<File>) => {
    if (busy) return;
    if (!request || !policy) {
      setNotice(unavailable);
      return;
    }
    const next = [...current.current];
    const uploads: QuestionAttachment[] = [];
    let warning = "";
    for (const file of input) {
      const problem = fileProblem(file, next, policy, t);
      if (problem) {
        warning ||= problem;
        continue;
      }
      const entry: QuestionAttachment = { id: crypto.randomUUID(), file, question, state: "uploading", progress: 0 };
      next.push(entry);
      uploads.push(entry);
    }
    setNotice(warning);
    if (!uploads.length) return;
    change(next);
    uploads.forEach(upload);
  };
  const submit = async (result: Reply) => {
    const attachments = current.current.map(({ question, ticket, state }) => {
      if (state !== "done" || !ticket) throw new Error(interrupted);
      return { question, ticket };
    });
    if (!attachments.length || result.action !== "accept") throw new Error(msg("Review your answer and try again."));
    try {
      const reply = await command<{ answered: boolean }>({ operation: "answer", result, attachments });
      if (reply.answered) return;
    } catch {
      // Only a positive reply can finish the form. A lost acknowledgement must not cause another attempt.
    }
    // The form ignores draft notifications while submitting. A disconnect may already
    // have invalidated all tickets in the shared draft during that interval.
    const saved = address && questionDrafts.read(address);
    if (saved?.attachments?.some((item) => item.state === "error")) restore(saved.attachments);
    throw new Error(unconfirmedAttachmentAnswer);
  };

  return { files, restore, add, remove, retry, submit, notice, clearNotice: () => setNotice(""), enabled: !!request };
}

type Uploads = ReturnType<typeof useQuestionUploads>;

export function answerDropTarget(uploads: Uploads, index: number) {
  return {
    onPaste: (event: ClipboardEvent) => {
      const hidden = hidesFiles(event.clipboardData);
      const { files } = sortDropped(event.clipboardData);
      if (!files.length && !hidden) return;
      event.preventDefault();
      event.stopPropagation();
      if (hidden) {
        void clipboardFiles().then((copied) => uploads.add(index, copied));
        return;
      }
      uploads.add(index, files);
    },
    onDragOver: (event: DragEvent) => {
      if (!hasFiles(event)) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = uploads.enabled ? "copy" : "none";
    },
    onDrop: (event: DragEvent) => {
      if (!hasFiles(event)) return;
      event.preventDefault();
      uploads.add(index, sortDropped(event.dataTransfer).files);
    },
  };
}

export function AnswerFileButton({
  uploads,
  index,
  disabled,
  onOpen,
}: {
  uploads: Uploads;
  index: number;
  disabled: boolean;
  onOpen: () => void;
}) {
  const t = useTranslation();
  const input = useRef<HTMLInputElement>(null);
  const [explain, setExplain] = useState(false);
  const label = t("Attach files to answer");
  return (
    <>
      {uploads.enabled && (
        <input
          hidden
          multiple
          type="file"
          ref={input}
          aria-label={label}
          disabled={disabled}
          onChange={(event) => {
            const source = event.currentTarget;
            if (source.files?.length) uploads.add(index, source.files);
            source.value = "";
          }}
        />
      )}
      <Button
        type="button"
        size="icon-sm"
        variant="ghost"
        className="text-secondary"
        aria-label={label}
        title={uploads.enabled ? label : t(unavailable)}
        disabled={disabled}
        aria-disabled={!uploads.enabled}
        onFocus={() => setExplain(!uploads.enabled)}
        onBlur={() => setExplain(false)}
        onClick={() => {
          onOpen();
          if (uploads.enabled) input.current?.click();
          else setExplain(true);
        }}
      >
        <ToolbarGlyph name="paperclip" className="size-4" />
      </Button>
      {explain && !uploads.enabled && (
        <span role="status" className="max-w-64 text-xs text-secondary">
          {t(unavailable)}
        </span>
      )}
    </>
  );
}

function FilePreview({ file }: { file: File }) {
  const [image, setImage] = useState("");
  useEffect(() => {
    if (!/^image\/(?:png|jpeg|gif|webp)$/iu.test(file.type)) return;
    const url = URL.createObjectURL(file);
    setImage(url);
    return () => URL.revokeObjectURL(url);
  }, [file]);
  return (
    <AttachmentMedia image={!!image}>
      {image ? <img alt="" src={image} /> : <Icon name="file-text" className="size-4" />}
    </AttachmentMedia>
  );
}

export function AnswerFiles({ uploads, index, disabled }: { uploads: Uploads; index: number; disabled: boolean }) {
  const t = useTranslation();
  const visible = uploads.files.filter((row) => row.question === index);
  if (!visible.length && !uploads.notice) return null;
  return (
    <div className="max-h-28 overflow-y-auto px-2 py-1">
      {visible.length > 0 && (
        <div role="group" aria-label={t("Attachments for this answer")} className="flex flex-wrap gap-1">
          {visible.map((item) => (
            <Attachment key={item.id} state={item.state} progress={item.progress} size="xs">
              <FilePreview file={item.file} />
              <AttachmentContent
                title={item.file.name}
                description={
                  item.error
                    ? t(item.error)
                    : item.state === "uploading"
                      ? t("Uploading {progress}%", { progress: item.progress ?? 0 })
                      : t("Uploaded")
                }
              />
              {item.state === "error" && item.error !== unsupported && (
                <AttachmentAction
                  disabled={disabled}
                  aria-label={t("Upload {name} again", { name: item.file.name })}
                  title={t("Upload again")}
                  onClick={() => uploads.retry(item)}
                >
                  <Icon name="refresh-cw" className="size-3.5" />
                </AttachmentAction>
              )}
              <AttachmentAction
                disabled={disabled}
                aria-label={t("Remove {name}", { name: item.file.name })}
                title={t("Remove")}
                onClick={() => uploads.remove(item)}
              >
                <Icon name="close" className="size-3.5" />
              </AttachmentAction>
            </Attachment>
          ))}
        </div>
      )}
      {uploads.notice && (
        <div role="alert" className="flex items-center justify-between gap-2 text-xs">
          {t(uploads.notice)}
          <Button variant="ghost" size="sm" onClick={uploads.clearNotice}>
            {t("Dismiss")}
          </Button>
        </div>
      )}
    </div>
  );
}
