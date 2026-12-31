// CPU, memory and disk of this machine in the thread details card, colored by whether work on it stalls. Rows, values,
// tooltips and the byte format are ported from T3 Code (ThreadDetailsMachineLoad.tsx and formatBytes.ts at 146d4b69).
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import type { PressureKind } from "./diagnostics-bindings";
import { useLocalPressure } from "./host-pressure";
import { useTranslation } from "./internationalization";
import { machineBytes, spacePercent, type Space } from "./thread-usage-model";
import { DetailsSection, UsageRow, UsageRows } from "./thread-usage-rows";

type Load = { cpu: number | null; cores: number; memory: Space | null; disk: Space | null };

export function ThreadLoad() {
  const t = useTranslation();
  const { data } = useQuery({
    queryKey: ["thread-machine-load"],
    queryFn: () => invoke<Load>("thread_machine_load"),
    refetchInterval: 5000,
    staleTime: 5000,
    retry: false,
  });
  const pressure = useLocalPressure();
  if (!data || (data.cpu === null && !data.memory && !data.disk)) return null;
  const tone = (kind: PressureKind) => (pressure?.notices.some((notice) => notice.kind === kind) ? "warning" : null);
  const cpu = data.cpu === null ? null : Math.round(data.cpu);
  const { memory, disk } = data;
  return (
    <DetailsSection label="Machine load">
      <UsageRows>
        {cpu !== null && (
          <UsageRow
            label="CPU"
            percent={cpu}
            tone={tone("cpu")}
            value={`${cpu}%`}
            title={`CPU: ${cpu}% used`}
            details={[
              tone("cpu")
                ? "Some tasks are waiting for a free CPU."
                : `${data.cores} CPU${data.cores === 1 ? "" : "s"}`,
            ]}
          />
        )}
        {memory && (
          <UsageRow
            label={t("Memory")}
            percent={spacePercent(memory)}
            tone={tone("memory")}
            value={`${machineBytes(memory.used)} / ${machineBytes(memory.total)}`}
            title={`Memory: ${spacePercent(memory)}% used`}
            details={[
              tone("memory")
                ? "Agents keep waiting while the system frees up memory."
                : `${machineBytes(memory.total - memory.used)} available`,
            ]}
          />
        )}
        {disk && (
          <UsageRow
            label="Disk"
            percent={spacePercent(disk)}
            tone={tone("disk")}
            value={`${machineBytes(disk.used)} / ${machineBytes(disk.total)}`}
            title={`Disk: ${spacePercent(disk)}% used`}
            details={[
              ...(tone("disk") ? ["Running low on disk space."] : []),
              `${machineBytes(disk.total - disk.used)} free of ${machineBytes(disk.total)}`,
            ]}
          />
        )}
      </UsageRows>
    </DetailsSection>
  );
}
