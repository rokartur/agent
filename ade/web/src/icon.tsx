import { Button } from "@rokartur/ui/button";
import { cn } from "cn";
import type { Ref } from "react";
import { icons, type IconName } from "../icons";
import { brands } from "./brands";

export function Icon({ name, ...rest }: { name: IconName; className?: string; ref?: Ref<HTMLSpanElement> }) {
  return <Glyph url={icons[name]} {...rest} />;
}

export function ToolbarGlyph({ name, className }: { name: IconName; className?: string }) {
  return <Glyph url={icons[name]} className={cn("toolbar-glyph", className)} />;
}

/** An agent or model provider mark from ade/assets/brands, drawn in the text color. */
export function Brand({ name, className }: { name: string; className?: string }) {
  return <Glyph url={brands[name]} className={className} />;
}

export function IconButton({
  label,
  icon,
  pressed,
  onClick,
}: {
  label: string;
  icon: IconName;
  pressed?: boolean;
  onClick: () => void;
}) {
  return (
    <Button size="icon-sm" variant="ghost" aria-label={label} title={label} aria-pressed={pressed} onClick={onClick}>
      <Icon name={icon} />
    </Button>
  );
}

export function Glyph({ url, className, ref }: { url: string; className?: string; ref?: Ref<HTMLSpanElement> }) {
  return (
    <span
      ref={ref}
      aria-hidden
      data-glyph=""
      // Inline, the glyph stands on a line of text, which made a button of a glyph alone 28 by 36 px.
      className={cn("inline-block size-4 shrink-0 bg-current [button[aria-label]>&:only-child]:block", className)}
      style={{ maskImage: `url("${url}")`, maskSize: "100% 100%" }}
    />
  );
}
