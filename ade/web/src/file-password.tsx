import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useEffect, useId, useRef } from "react";
import { useTranslation } from "./internationalization";

export type Password = { incorrect: boolean; send: (value: string) => void };

/** Hand user input directly to this open attempt. Never store it with the document or in application state. */
export function Unlock({ lock }: { lock: Password }) {
  const t = useTranslation();
  const field = useRef<HTMLInputElement>(null);
  const status = useId();
  useEffect(() => {
    if (lock.incorrect || document.activeElement === document.body) field.current?.focus();
  }, [lock]);
  return (
    <form
      className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 p-4"
      autoComplete="off"
      onSubmit={(event) => {
        event.preventDefault();
        event.stopPropagation();
        const value = field.current?.value;
        event.currentTarget.reset();
        if (value) lock.send(value);
      }}
    >
      <p id={status} role={lock.incorrect ? "alert" : "status"} className="text-sm">
        {lock.incorrect ? t("Incorrect password. Try again.") : t("This file requires a password.")}
      </p>
      <div className="flex w-full max-w-xs items-center gap-2">
        <div className="min-w-0 flex-1 rounded-lg border border-border-strong bg-background shadow-xs focus-within:border-ring dark:bg-white/[0.04]">
          <Input
            ref={field}
            type="password"
            autoComplete="off"
            label={t("File password")}
            aria-label={t("File password")}
            aria-describedby={status}
            className="h-[30px]! min-h-0! rounded-lg border-0 bg-transparent px-[11px] leading-[30px]"
            maxLength={1024}
            hideLabel
            required
          />
        </div>
        <Button
          type="submit"
          className="h-8 gap-2 rounded-lg border-[var(--window-primary)] bg-[var(--window-primary)] px-[11px] text-[var(--window-primary-foreground,#fff)]! shadow-[var(--window-shadow)] hover:bg-[var(--window-primary)] hover:brightness-110"
        >
          {t("Unlock")}
        </Button>
      </div>
    </form>
  );
}
