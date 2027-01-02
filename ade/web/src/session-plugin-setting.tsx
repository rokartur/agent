import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useRef, useState } from "react";
import { useTranslation } from "./internationalization";
import { composing } from "./keys";

// CLI edit replies carry a command draft. Only open a field for the exact setting
// requested, so a response cannot silently retarget an edit to another plugin.
export function pluginField(command: string, draft: string | null) {
  if (!command.startsWith("/plugins edit ") || !draft?.startsWith("/plugins set ")) return null;
  try {
    const target: unknown = JSON.parse(command.slice("/plugins edit ".length));
    const data: unknown = JSON.parse(draft.slice("/plugins set ".length));
    if (
      !Array.isArray(target) ||
      target.length !== 2 ||
      !Array.isArray(data) ||
      data.length !== 3 ||
      !data.every((v) => typeof v === "string") ||
      data[0] !== target[0] ||
      data[1] !== target[1]
    )
      return null;
    return { plugin: String(data[0]), name: String(data[1]), value: String(data[2]) };
  } catch {
    return null;
  }
}

export function PluginSetting({
  field,
  run,
  pending,
  error,
}: {
  field: NonNullable<ReturnType<typeof pluginField>>;
  run: (command: string) => void;
  pending: boolean;
  error: string;
}) {
  const t = useTranslation();
  const [value, setValue] = useState(field.value);
  const input = useRef<HTMLInputElement>(null);
  const cancel = () => {
    if (!pending) run("/plugins settings " + field.plugin);
  };
  return (
    <Dialog
      open
      onOpenChange={(shown) => {
        if (!shown) cancel();
      }}
    >
      <DialogPopup initialFocus={() => input.current}>
        <DialogHeader title={field.plugin} description={t("Use the terminal for private settings.")} />
        <DialogBody>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              if (!pending) run("/plugins set " + JSON.stringify([field.plugin, field.name, value]));
            }}
          >
            <Input
              ref={input}
              label={field.name}
              value={value}
              disabled={pending}
              onChange={(event) => setValue(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter" && (composing(event.nativeEvent) || event.repeat)) event.preventDefault();
              }}
            />
            {error && (
              <p role="alert" className="text-danger">
                {error}
              </p>
            )}
            <div className="flex justify-end gap-2">
              <Button type="button" disabled={pending} variant="secondary" onClick={cancel}>
                {t("Cancel")}
              </Button>
              <Button type="submit" disabled={pending}>
                {t("Save")}
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
