import { ComposerAddMenu } from "./window-snapshot";
import { DictationControls } from "./dictation";
import { Button } from "@rokartur/ui/button";
import {
  MenuItem,
  PromptInput,
  PromptInputActions,
  PromptInputAttachments,
  PromptInputBody,
  PromptInputContextUsage,
  PromptInputFooter,
  PromptInputMenu,
  PromptInputQueue,
  PromptInputSelect,
  PromptInputSubmit,
  PromptInputTextarea,
  PromptInputTools,
  usePromptInput,
  type PromptMessage,
} from "@rokartur/ui/prompt-input";
import { AnnotateDialog } from "./annotate-dialog";
import { onComposerAttach } from "./composer-attachments";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useImperativeHandle, useRef, useState, type Ref } from "react";
import {
  agentsOnPath,
  answer,
  cancelTurn,
  saveAttachment,
  saveDraft,
  sendPrompt,
  sessionFiles,
  setOption,
  switchAgent,
  warmSession,
  type Command,
  type ConfigOption,
} from "./ipc";
import type { openRequest } from "./thread";

export type ComposerHandle = {
  editPrompt: (text: string) => void;
  quoteReply: (selection: string, comment?: string) => void;
};

type Props = {
  ref?: Ref<ComposerHandle>;
  id: string;
  /** The stored draft: the text left in the composer, or the prompt a rewind took back. */
  draft: string;
  working: boolean;
  enterSends: boolean;
  /** The agent's pickers: model, effort, permission mode and its own. */
  config: ConfigOption[];
  commands: Command[];
  /** The command line of the session's agent. */
  agent: string[];
  /** After the agent changed: the thread reads the session again. */
  onAgentSwitched: () => Promise<unknown>;
  /** The agent's context window, once it reported one. */
  usage: { used: number; size: number } | null;
  cost: number | null;
  /** The permission request or question the agent waits on. */
  request: ReturnType<typeof openRequest>;
};

/** The agent's commands for the `/` menu, or its skills (`skill:` commands) for the `$` menu; both insert the command. */
function commandItems(commands: Command[], trigger: "/" | "$") {
  const items = [];
  for (const command of commands) {
    const skill = command.name.startsWith("skill:") ? command.name.slice("skill:".length) : null;
    if (trigger === "$" && skill === null) continue;
    items.push({
      value: command.name,
      label: `${trigger}${skill ?? command.name}`,
      description: command.description || undefined,
      hint: command.hint || undefined,
      insert: `/${command.name} `,
    });
  }
  return items;
}

/** The keys that step a picker to its next choice, as in the gpui ADE. */
const SHORTCUTS: Record<string, string> = { model: "mod+shift+m", thought_level: "mod+shift+e", mode: "mod+shift+a" };

/** The prompt box under a thread: Enter sends, a prompt sent while the agent works waits in the queue. */
export function Composer({
  ref,
  id,
  draft,
  working,
  enterSends,
  config,
  commands,
  agent,
  onAgentSwitched,
  usage,
  cost,
  request,
}: Props) {
  const agents = useQuery({ queryKey: ["agents"], queryFn: agentsOnPath, staleTime: Infinity });
  const pickAgent = async (value: string) => {
    const picked = agents.data?.find((choice) => choice.command.join(" ") === value);
    if (!picked) return;
    await switchAgent(id, picked.command);
    await onAgentSwitched();
    // The new agent starts now, so its pickers show before the next prompt.
    await warmSession(id);
  };
  const [text, setText] = useState(draft);
  const root = useRef<HTMLDivElement>(null);
  useImperativeHandle(
    ref,
    () => ({
      editPrompt(text) {
        setText(text);
        root.current?.querySelector("textarea")?.focus();
      },
      quoteReply(selection, comment = "") {
        const quote =
          selection
            .trim()
            .split(/\r?\n/)
            .map((line) => `> ${line}`)
            .join("\n") +
          "\n\n" +
          comment;
        setText((draft) =>
          draft ? draft + (draft.endsWith("\n\n") ? "" : draft.endsWith("\n") ? "\n" : "\n\n") + quote : quote,
        );
        root.current?.querySelector("textarea")?.focus();
      },
    }),
    [],
  );
  const [shownDraft, setShownDraft] = useState(draft);
  if (draft !== shownDraft) {
    setShownDraft(draft);
    setText(draft);
  }
  const [sending, setSending] = useState(false);
  const [speechError, setSpeechError] = useState<string | null>(null);
  // Listed once the prompt has an `@`, and again after a minute.
  const files = useQuery({
    queryKey: ["files", id],
    queryFn: () => sessionFiles(id),
    enabled: text.includes("@"),
    staleTime: 60_000,
  });
  // The text is saved as the session's draft when the thread is left.
  const latest = useRef({ text, draft });
  latest.current = { text, draft };
  useEffect(
    () => () => {
      if (latest.current.text !== latest.current.draft) void saveDraft(id, latest.current.text);
    },
    [id],
  );

  const submit = async ({ text: prompt, files }: PromptMessage) => {
    setSending(true);
    try {
      // Each file's upload saved it in the store; its result is the path.
      await sendPrompt(
        id,
        prompt,
        files.map((file) => file.result as string),
      );
    } finally {
      setSending(false);
    }
  };

  return (
    <div ref={root} className="flex flex-none flex-col gap-2 px-4 pb-4">
      {request && <Request id={id} request={request} />}
      {speechError && (
        <p role="alert" className="text-warning text-xs">
          Dictation stopped: {speechError}
        </p>
      )}
      <PromptInput
        aria-label="Composer"
        value={text}
        onValueChange={setText}
        onSubmit={submit}
        status={working || sending ? "streaming" : "ready"}
        onStop={() => void cancelTurn(id)}
        submitOn={enterSends ? "enter" : "mod+enter"}
        upload={(file) => saveAttachment(file)}
        globalDrop
      >
        <PromptInputQueue />
        <ComposerAttachmentBridge sessionId={id} />
        <PromptInputAttachments />
        <PromptInputBody>
          <PromptInputTextarea placeholder="Ask anything. @ files, $ skills, / commands" />
          <PromptInputMenu trigger="/" label="Commands" items={commandItems(commands, "/")} />
          <PromptInputMenu trigger="$" label="Skills" items={commandItems(commands, "$")} />
          <PromptInputMenu
            trigger="@"
            mode="text"
            label="Files"
            items={(files.data ?? []).map((path) => ({ value: path, label: path, insert: `@${path} ` }))}
          />
        </PromptInputBody>
        <PromptInputFooter>
          <PromptInputTools>
            <ComposerAddWithAnnotate />
            {(agents.data?.length ?? 0) > 0 && (
              <PromptInputSelect
                label="Agent"
                heading="Agent"
                options={(agents.data ?? []).map((choice) => ({ value: choice.command.join(" "), label: choice.name }))}
                value={agent.join(" ")}
                onValueChange={(value) => void pickAgent(value)}
              />
            )}
            {config.map((option) => (
              <PromptInputSelect
                key={option.id}
                label={option.name}
                heading={option.name}
                shortcut={SHORTCUTS[option.category]}
                options={option.choices.map((choice) => ({
                  value: choice.value,
                  label: choice.name || choice.value,
                  description: choice.description || undefined,
                }))}
                value={option.current}
                onValueChange={(value) => void setOption(id, option, value)}
              />
            ))}
          </PromptInputTools>
          <PromptInputActions>
            <DictationControls
              onTranscript={(spoken) =>
                setText((current) =>
                  current && !current.endsWith(" ") ? `${current} ${spoken} ` : `${current}${spoken} `,
                )
              }
              onError={setSpeechError}
            />
            {usage && usage.size > 0 && (
              <PromptInputContextUsage used={usage.used} limit={usage.size} cost={cost ?? undefined} />
            )}
            <PromptInputSubmit />
          </PromptInputActions>
        </PromptInputFooter>
      </PromptInput>
    </div>
  );
}

function ComposerAttachmentBridge({ sessionId }: { sessionId: string }) {
  const { addFiles } = usePromptInput();
  useEffect(() => onComposerAttach(sessionId, addFiles), [sessionId, addFiles]);
  return null;
}

function ComposerAddWithAnnotate() {
  const { addFiles } = usePromptInput();
  const [image, setImage] = useState<File | null>(null);
  const pickImage = () => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = "image/png,image/jpeg,image/webp,image/gif";
    input.onchange = () => {
      const picked = input.files?.[0] ?? null;
      if (picked) setImage(picked);
    };
    input.click();
  };
  return (
    <>
      <ComposerAddMenu>
        <MenuItem onSelect={pickImage}>Annotate an image</MenuItem>
      </ComposerAddMenu>
      <AnnotateDialog
        file={image}
        onClose={() => setImage(null)}
        onDone={(annotated) => {
          addFiles([annotated]);
          setImage(null);
        }}
      />
    </>
  );
}

/** The agent's open permission request or question, answered with one of its options. */
function Request({ id, request }: { id: string; request: NonNullable<Props["request"]> }) {
  const reply = (value: unknown) => void answer(id, request.request, value);
  if (request.kind === "permission")
    return (
      <div role="group" aria-label={request.title} className="flex flex-wrap items-center gap-2 text-sm">
        <span className="min-w-0 flex-1 truncate">{request.title}</span>
        {request.options.map((option) => (
          <Button
            key={option.id}
            size="sm"
            variant={option.kind.startsWith("allow") ? "primary" : "secondary"}
            onClick={() => reply({ outcome: { outcome: "selected", optionId: option.id } })}
          >
            {option.name || option.id}
          </Button>
        ))}
      </div>
    );
  return (
    <div role="group" aria-label={request.message} className="flex flex-wrap items-center gap-2 text-sm">
      <span className="min-w-0 flex-1 truncate">{request.message}</span>
      {request.choices.map(([value, label]) => (
        <Button
          key={value}
          size="sm"
          variant="secondary"
          onClick={() => reply({ action: "accept", content: { [request.field]: value } })}
        >
          {label}
        </Button>
      ))}
      <Button size="sm" variant="ghost" onClick={() => reply({ action: "decline" })}>
        Decline
      </Button>
    </div>
  );
}
