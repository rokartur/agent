import { Tabs, TabsContent, TabsList, TabsTrigger } from "@rokartur/ui/tabs";
import { useState } from "react";

const Row = ({ tabs, first = 0, off = -1, className }: { tabs: string[]; first?: number; off?: number; className?: string }) => {
  const [value, setValue] = useState(tabs[first]!);
  return (
    <Tabs value={value} onValueChange={setValue}>
      <TabsList aria-label={tabs[0]}>
        {tabs.map((tab, index) => <TabsTrigger key={tab} value={tab} disabled={index === off} className={className}>{tab}</TabsTrigger>)}
      </TabsList>
      {/* One panel that stays, as in session-tasks.tsx. */}
      <TabsContent value={value}>What {value} shows</TabsContent>
    </Tabs>
  );
};

export default () => (
  <div style={{ display: "flex", flexDirection: "column", gap: 24, padding: 24 }}>
    <Row tabs={["All", "Agents", "Commands"]} />
    <Row tabs={["Current workspace", "All workspaces", "Another"]} off={2} className="text-secondary" />
    <div style={{ width: 220 }}><Row tabs={["Everything", "Commands", "Agents", "Monitors", "Workflows"]} first={2} /></div>
  </div>
);
