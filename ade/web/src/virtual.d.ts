declare module "virtual:icons" {
  export const surface: Record<import("../icons").SurfaceIcon, string>;
  export const toolbar: Record<import("../icons").ToolbarIcon, string>;
  export const iconSet: "iconly" | "lucide";
  export const icons: Record<import("../icons").IconName, string>;
}
