import { Button } from "@rokartur/ui/button";
import { cn } from "cn";
import type { Ref } from "react";
import { icons, surface, toolbar } from "virtual:icons";
import type { IconName, SurfaceIcon, ToolbarIcon } from "../icons";
import { brands } from "./brands";

/** An Iconly glyph, or its Lucide equivalent in a checkout without the private submodule. */
export function Icon({ name, ...rest }: { name: IconName; className?: string; ref?: Ref<HTMLSpanElement> }) {
  return <Glyph url={icons[name]} {...rest} />;
}

export function ToolbarGlyph({ name, className }: { name: ToolbarIcon; className?: string }) {
  return <Glyph url={toolbar[name]} className={cn("toolbar-glyph", className)} />;
}

/** A glyph by the name the settings, diagnostics and file previews use. */
export function SurfaceGlyph({ name, className }: { name: SurfaceIcon; className?: string }) {
  return <Glyph url={surface[name]} className={className} />;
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
