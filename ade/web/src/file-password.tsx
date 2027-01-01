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
        <div className="min-w-0 flex-1">
          <Input
            ref={field}
            type="password"
            autoComplete="off"
            label={t("File password")}
            aria-label={t("File password")}
            aria-describedby={status}
            maxLength={1024}
            hideLabel
            required
          />
        </div>
        <Button type="submit">{t("Unlock")}</Button>
      </div>
    </form>
  );
}
