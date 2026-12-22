import { cn } from "cn";
import { icons, surface, toolbar } from "virtual:icons";
import type { IconName, SurfaceIcon, ToolbarIcon } from "../icons";
import { brands } from "./brands";

/** An Iconly glyph, or its Lucide equivalent in a checkout without the private submodule. */
export function Icon({ name, className }: { name: IconName; className?: string }) {
  return <Glyph url={icons[name]} className={className} />;
}

export function ToolbarGlyph({ name, className }: { name: ToolbarIcon; className?: string }) {
  return <Glyph url={toolbar[name]} className={cn("toolbar-glyph", className)} />;
}

/** A glyph of the surfaces' set, drawn by Lucide where Iconly has none like it. */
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
    <button
      aria-label={label}
      title={label}
      aria-pressed={pressed}
      onClick={onClick}
      className="rounded-md p-1.5 text-secondary hover:bg-surface-muted hover:text-foreground aria-pressed:text-foreground"
    >
      <Icon name={icon} />
    </button>
  );
}

function Glyph({ url, className }: { url: string; className?: string }) {
  return (
    <span
      aria-hidden
      className={cn("inline-block size-4 shrink-0 bg-current", className)}
      style={{ maskImage: `url("${url}")`, maskSize: "100% 100%" }}
    />
  );
}
