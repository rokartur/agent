import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { useLayoutEffect, useRef, useState, type ComponentProps, type ReactNode } from "react";
import { useComing } from "./coming";
import "./composer-banner.css";
import { Icon, ToolbarGlyph } from "./icon";
import { useTranslation } from "./internationalization";

/** The cards over the composer, the first on top. `detached` cards stand apart, each a whole card of its own. */
export function ComposerBanners({ detached = false, children }: { detached?: boolean; children?: ReactNode }) {
  return (
    <div data-composer-banner-stack="" data-detached={detached ? "" : undefined} className="composer-banners">
      {children}
    </div>
  );
}

/** One card: an icon, a title and a description on one line, and what can be done about it. */
export function ComposerBanner({
  variant,
  icon,
  title,
  description,
  actions,
  onDismiss,
  dismissLabel = "Dismiss",
  children,
  ...card
}: Omit<ComponentProps<"div">, "title" | "ref"> & {
  variant?: "warning" | "error";
  icon: ReactNode;
  title: string;
  description?: string;
  actions?: ReactNode;
  onDismiss?: () => void;
  dismissLabel?: string;
}) {
  const t = useTranslation();
  const node = useRef<HTMLDivElement>(null);
  useComing(node, { from: { y: 6 }, to: { y: 3 } });
  return (
    <div ref={node} role={variant ? "alert" : "status"} {...card} data-variant={variant} className="composer-banner">
      <div className="composer-banner-row">
        <span aria-hidden="true" className="composer-banner-icon">
          {icon}
        </span>
        <span className="composer-banner-text">
          <CutText className="composer-banner-title" text={title} />
          {description && <CutText className="composer-banner-description" text={description} />}
        </span>
        {actions && <span className="composer-banner-actions">{actions}</span>}
        {onDismiss && (
          <BannerButton icon aria-label={t(dismissLabel)} title={t(dismissLabel)} onClick={onDismiss}>
            <ToolbarGlyph name="x" className="size-3.5" />
          </BannerButton>
        )}
      </div>
      {children}
    </div>
  );
}

export function BannerButton({ icon = false, ...button }: ComponentProps<"button"> & { icon?: boolean }) {
  return <button type="button" data-icon={icon ? "" : undefined} {...button} className="composer-banner-button" />;
}

/** Text on one line. When it does not fit, a button after it opens all of it. */
function CutText({ text, className }: { text: string; className: string }) {
  const t = useTranslation();
  const line = useRef<HTMLSpanElement>(null);
  const details = useRef<HTMLButtonElement>(null);
  const [cut, setCut] = useState(false);
  useLayoutEffect(() => {
    const node = line.current!;
    const range = document.createRange();
    const measure = () => {
      range.selectNodeContents(node);
      // The button's own room counts as the text's: it must not be what keeps the text cut.
      const room = node.getBoundingClientRect().width + (details.current ? details.current.offsetWidth + 4 : 0);
      setCut(getComputedStyle(node).position === "absolute" || range.getBoundingClientRect().width > room + 0.01);
    };
    measure();
    const resize = new ResizeObserver(measure);
    resize.observe(node);
    resize.observe(node.parentElement!);
    return () => resize.disconnect();
  }, [text]);
  return (
    <>
      <span ref={line} className={className}>
        {text}
      </span>
      {cut && (
        <Popover openOnHover>
          <PopoverTrigger
            ref={details}
            type="button"
            aria-label={t("Show details: {title}", { title: text })}
            data-icon=""
            className="composer-banner-button self-center"
          >
            <Icon name="info" className="size-3.5" />
          </PopoverTrigger>
          <PopoverContent
            side="top"
            align="end"
            className="max-h-[min(24rem,40dvh)] max-w-[min(30rem,calc(100vw-2rem))] overflow-y-auto text-xs whitespace-normal wrap-anywhere"
          >
            {text}
          </PopoverContent>
        </Popover>
      )}
    </>
  );
}
