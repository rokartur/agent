import { cn } from "cn";
import { icons } from "virtual:icons";
import type { IconName } from "../icons";
import { brands } from "./brands";

/** A UI icon by its Lucide name, drawn in the text color. */
export function Icon({ name, className }: { name: IconName; className?: string }) {
  return <Glyph url={icons[name]} className={className} />;
}

/** An agent or model provider mark from ade/assets/brands, drawn in the text color. */
export function Brand({ name, className }: { name: string; className?: string }) {
  return <Glyph url={brands[name]} className={className} />;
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
