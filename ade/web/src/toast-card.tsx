import { buttonClass } from "@rokartur/ui/button";
import { ToastStackIcon, useToastStackItem } from "@rokartur/ui/toast-stack";
import { cn } from "cn";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState, type ReactNode } from "react";
import { Icon } from "./icon";
import { DrawnCheck, IconSwap } from "./icon-swap";
import { useTranslation } from "./internationalization";
import { arriving, ms } from "./motion";

/** An error of this many characters is cut to four lines. */
const LONG_ERROR = 180;

/** What a toast shows. `children` are buttons before its own action: with them both sit under the text. Callers
 * outside React have no translation at hand, so a toast's English text is translated here. */
export function ToastCard({ onClose, children }: { onClose?: (id: string) => void; children?: ReactNode }) {
  const t = useTranslation();
  const { toast, closeRef, dismiss, runAction } = useToastStackItem();
  const { type, action } = toast;
  const description = t(toast.description ?? "");
  const copied = type === "error" ? description : "";
  const actionButton = action && (
    <button type="button" className={cn(buttonClass({ size: "sm" }), TOAST_BUTTON)} onClick={runAction}>
      {t(action.label)}
    </button>
  );
  return (
    <>
      <ToastStackIcon className="w-4 [&_svg]:size-4" />
      <div className="flex min-w-0 flex-1 flex-col gap-0.5 text-sm leading-5">
        <span className="relative min-w-0 font-medium wrap-break-word">
          <Crossfade text={t(toast.title)} />
        </span>
        {type === "error" && description.length >= LONG_ERROR ? (
          <LongDescription text={description} />
        ) : (
          description && (
            <p className="relative min-w-0 text-muted wrap-break-word select-text">
              <Crossfade text={description} />
            </p>
          )
        )}
        {children && (
          <div className="flex gap-1.5 has-[button]:mt-1.5">
            {children}
            {actionButton}
          </div>
        )}
      </div>
      <div className="-my-0.5 flex shrink-0 items-center gap-1.5">
        {copied && <CopyError text={copied} />}
        {!children && actionButton}
        <button
          ref={closeRef}
          type="button"
          aria-label={t("Dismiss notification")}
          className={cn(buttonClass({ variant: "ghost", size: "icon-xs" }), "press")}
          onClick={() => {
            onClose?.(toast.id);
            dismiss();
          }}
        >
          <Icon name="close" className="size-3.5" />
        </button>
      </div>
    </>
  );
}

export const TOAST_BUTTON = "h-6 min-h-6 rounded-md px-1.75 text-xs";

/** What the toast says now takes the place of what it said. */
function Crossfade({ text }: { text: string }) {
  return (
    <AnimatePresence mode="popLayout" initial={false}>
      <motion.span
        key={text}
        className="block"
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        exit={{ opacity: 0 }}
        transition={{ ...arriving, duration: ms.fast / 1000 }}
      >
        {text}
      </motion.span>
    </AnimatePresence>
  );
}

function LongDescription({ text }: { text: string }) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <div className="min-w-0">
      <p
        className={cn(
          "min-w-0 text-muted wrap-break-word select-text",
          open ? "max-h-48 overflow-y-auto overscroll-contain pr-0.5" : "line-clamp-4",
        )}
      >
        {text}
      </p>
      <button
        type="button"
        aria-expanded={open}
        className="inline-flex items-center gap-1 rounded-md py-0.5 text-left text-xs font-medium text-muted hover:text-foreground"
        onClick={() => setOpen(!open)}
      >
        <Icon
          name="chevron-down"
          className={cn(
            "size-3.5 opacity-80 transition-[rotate] duration-(--duration-spring) ease-spring",
            open && "rotate-180",
          )}
        />
        {open ? t("Show less") : t("Show more")}
      </button>
    </div>
  );
}

function CopyError({ text }: { text: string }) {
  const t = useTranslation();
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);
  const label = copied ? t("Copied error") : t("Copy error");
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      className="grid size-5 place-items-center rounded-md text-muted/80 hover:text-muted"
      onClick={() => void navigator.clipboard.writeText(text).then(() => setCopied(true))}
    >
      <IconSwap at={copied}>
        {copied ? <DrawnCheck className="text-success" /> : <Icon name="copy" className="size-3" />}
      </IconSwap>
    </button>
  );
}
