import { SkeletonPlaceholder } from "@rokartur/ui/skeleton";

export default () => (
  <div style={{ display: "flex", flexDirection: "column", gap: 24, padding: 24 }}>
    <SkeletonPlaceholder lines={2} label="Loading usage access" />
    <SkeletonPlaceholder lines={8} label="Loading usage" />
    <SkeletonPlaceholder className="h-5 w-40 rounded" />
    <SkeletonPlaceholder className="h-28 w-full rounded-xl" />
  </div>
);
