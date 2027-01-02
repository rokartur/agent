// The condition of a keybinding as rows and groups, next to its text: WhenExpressionBuilder of T3 Code's
// KeybindingsSettings.tsx at 3f4e5a2. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { cn } from "cn";
import { useState, type ComponentProps, type ReactNode } from "react";
import { ChoiceSelect } from "./choice-select";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { formatWhen, MAX_KEYBINDING_WHEN_LENGTH, parseWhen, whenError, type WhenNode } from "./keys-rules";
import { unknownConditions, unknownConditionText, WHEN_VARIABLES } from "./keys-settings-model";
import {
  conditionNode,
  conditionOf,
  defaultGroup,
  joined,
  membersOf,
  UNSET,
  withoutUnset,
  type Condition,
  type Operator,
} from "./keys-when";
import { Tip } from "./tooltip";

// T3 Code's order: the everyday conditions, then the others by name.
const EVERYDAY = [
  "terminalFocus",
  "terminalOpen",
  "previewOpen",
  "composerEmpty",
  "isWeb",
  "isDesktop",
  "true",
  "false",
];
const VARIABLES = [
  ...EVERYDAY,
  ...WHEN_VARIABLES.filter((name) => !EVERYDAY.includes(name)).toSorted((a, b) => a.localeCompare(b, "en")),
];

export function WhenBuilder({
  when,
  onChange,
  onDone,
}: {
  when: string;
  onChange: (when: string) => void;
  onDone: () => void;
}) {
  const t = useTranslation();
  const [node, setNode] = useState(() => parseWhen(when) ?? undefined);
  const problem = whenError(when, t);

  const type = (text: string) => {
    onChange(text);
    if (!whenError(text)) setNode(parseWhen(text) ?? undefined);
  };
  const edit = (next: WhenNode | undefined) => {
    const kept = withoutUnset(next);
    setNode(next);
    onChange(kept ? formatWhen(kept) : "");
  };
  const add = (next: WhenNode) => edit(node ? { type: "and", left: node, right: next } : next);
  const addCondition = () => add(UNSET);
  const addGroup = () => add(defaultGroup("or"));

  return (
    <div className="w-[min(34rem,calc(100vw-4rem))] space-y-3">
      <div className="flex items-center justify-between gap-3">
        <span className="text-sm font-medium">{t("When")}</span>
        <span className="flex gap-2">
          <AddButton disabled={!!problem} onClick={addCondition}>
            {t("Condition")}
          </AddButton>
          <AddButton disabled={!!problem} onClick={addGroup}>
            {t("Group")}
          </AddButton>
        </span>
      </div>
      <div className="relative">
        <Input
          label={t("When expression")}
          hideLabel
          value={when}
          placeholder={t("Always")}
          error={problem || undefined}
          spellCheck={false}
          autoComplete="off"
          className="min-h-7 pr-8 pl-2.5 font-mono text-xs"
          onChange={(event) => type(event.currentTarget.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.nativeEvent.isComposing && !problem) onDone();
          }}
        />
        {!problem && <UnknownMark of={parseWhen(when) ?? undefined} />}
      </div>
      <div className="relative">
        <div inert={!!problem} className="max-h-[min(24rem,50vh)] overflow-y-auto">
          {node ? (
            <NodeEditor node={node} depth={0} onChange={edit} onRemove={() => edit(undefined)} />
          ) : (
            <div className="flex flex-wrap gap-2 rounded-md border border-dashed border-border bg-surface-muted/30 p-3">
              <AddButton variant="primary" onClick={addCondition}>
                {t("Condition")}
              </AddButton>
              <AddButton onClick={addGroup}>{t("Group")}</AddButton>
            </div>
          )}
        </div>
        {problem && (
          <p className="pointer-events-none absolute inset-0 flex animate-rise items-center justify-center rounded-control border border-danger/30 bg-surface-raised/85 p-4 text-center text-xs text-danger">
            {when.length > MAX_KEYBINDING_WHEN_LENGTH
              ? problem
              : t("Fix the expression above to continue editing visually.")}
          </p>
        )}
      </div>
    </div>
  );
}

type Editor = {
  node: WhenNode;
  depth: number;
  onChange: (node: WhenNode) => void;
  /** Absent for what a Not holds, which goes with its Not. */
  onRemove?: () => void;
};

function NodeEditor({ node, depth, onChange, onRemove }: Editor) {
  const condition = conditionOf(node);
  if (condition)
    return (
      <ConditionRow
        condition={condition}
        depth={depth}
        onChange={(next) => onChange(conditionNode(next))}
        onRemove={onRemove}
      />
    );
  if (node.type === "not") return <NotGroup inner={node.node} depth={depth} onChange={onChange} onRemove={onRemove} />;
  return <Group node={node} depth={depth} onChange={onChange} onRemove={onRemove} />;
}

function ConditionRow({
  condition,
  depth,
  onChange,
  onRemove,
}: {
  condition: Condition;
  depth: number;
  onChange: (condition: Condition) => void;
  onRemove?: () => void;
}) {
  const t = useTranslation();
  const { name, negated } = condition;
  const names = !name || VARIABLES.includes(name) ? VARIABLES : [name, ...VARIABLES];
  return (
    <div className="flex animate-rise items-center gap-2 rounded-md border border-border bg-background/60 p-2">
      <NotToggle
        label={name ? t("Negate {condition}", { condition: name }) : t("Negate condition")}
        pressed={negated}
        onPress={() => onChange({ name, negated: !negated })}
      />
      <div className="relative min-w-0 flex-1">
        <ChoiceSelect
          small
          label={t("Condition")}
          value={name}
          shown={name || t("Condition")}
          options={names.map((value) => ({ value, label: value }))}
          onChange={(next) => onChange({ name: next, negated })}
          className={cn("w-full", !name && "text-muted")}
        />
        {name && <UnknownMark of={{ type: "identifier", name }} inSelect />}
      </div>
      {onRemove && <RemoveButton what={t("Remove condition")} depth={depth} onClick={onRemove} />}
    </div>
  );
}

function NotGroup({ inner, depth, onChange, onRemove }: Omit<Editor, "node"> & { inner: WhenNode }) {
  const t = useTranslation();
  return (
    <div className={cn(GROUP, depth > 0 && "bg-background/50")}>
      <div className="flex items-center gap-2">
        <NotToggle label={t("Negate group")} pressed onPress={() => onChange(inner)} />
        {onRemove && <RemoveButton what={t("Remove group and its conditions")} depth={depth} onClick={onRemove} />}
      </div>
      <Branch>
        <NodeEditor node={inner} depth={depth + 1} onChange={(next) => onChange({ type: "not", node: next })} />
      </Branch>
    </div>
  );
}

function Group({ node, depth, onChange, onRemove }: Editor) {
  const t = useTranslation();
  const operator: Operator = node.type === "or" ? "or" : "and";
  const members = membersOf(node, operator);
  const rebuild = (next: WhenNode[], by = operator) => onChange(joined(next, by)!);
  return (
    <div className={cn(GROUP, depth > 0 && "bg-background/50")}>
      <div className="flex flex-wrap items-center gap-2">
        <ChoiceSelect
          small
          label={t("Group")}
          value={operator}
          options={[
            { value: "and", label: t("and") },
            { value: "or", label: t("or") },
          ]}
          onChange={(next) => rebuild(members, next)}
          className="w-24"
        />
        <AddButton onClick={() => rebuild([...members, UNSET])}>{t("Condition")}</AddButton>
        <AddButton onClick={() => rebuild([...members, defaultGroup(operator === "and" ? "or" : "and")])}>
          {t("Group")}
        </AddButton>
        {onRemove && <RemoveButton what={t("Remove group and its conditions")} depth={depth} onClick={onRemove} />}
      </div>
      {members.map((member, at) => (
        <Branch key={at}>
          <NodeEditor
            node={member}
            depth={depth + 1}
            onChange={(next) => rebuild(members.with(at, next))}
            onRemove={() => rebuild(members.toSpliced(at, 1))}
          />
        </Branch>
      ))}
    </div>
  );
}

const GROUP = "animate-rise space-y-2 rounded-control border border-border bg-surface-muted/30 p-2";

/** A member of a group on the lines that join it to the group's head. */
function Branch({ children }: { children: ReactNode }) {
  return (
    <div className="relative pl-4">
      <span aria-hidden className="absolute inset-y-0 left-1.5 w-px bg-border" />
      <span aria-hidden className="absolute top-4 left-1.5 h-px w-2.5 bg-border" />
      {children}
    </div>
  );
}

function AddButton({ children, variant = "secondary", ...props }: ComponentProps<typeof Button>) {
  return (
    <Button {...props} size="sm" variant={variant} className="gap-1 px-2 text-xs">
      <Icon name="plus" className="size-3.5" />
      {children}
    </Button>
  );
}

function NotToggle({ label, pressed, onPress }: { label: string; pressed: boolean; onPress: () => void }) {
  const t = useTranslation();
  return (
    <Button
      size="sm"
      variant="secondary"
      aria-label={label}
      aria-pressed={pressed}
      onClick={onPress}
      className="min-w-10 px-2 text-xs aria-pressed:bg-surface-pressed dark:aria-pressed:bg-surface-pressed"
    >
      {t("Not")}
    </Button>
  );
}

function RemoveButton({ what, depth, onClick }: { what: string; depth: number; onClick: () => void }) {
  const t = useTranslation();
  const label = depth === 0 ? t("Clear all conditions") : what;
  return (
    <Tip label={label}>
      <Button size="sm" variant="ghost" aria-label={label} onClick={onClick} className="ml-auto w-7 flex-none px-0">
        <Icon name="minus" className="size-3.5" />
      </Button>
    </Tip>
  );
}

/** A warning at the end of a field that names a condition the window does not know. */
function UnknownMark({ of, inSelect }: { of: WhenNode | undefined; inSelect?: boolean }) {
  const t = useTranslation();
  const label = unknownConditionText(unknownConditions(of), t);
  if (!label) return null;
  return (
    <Tip
      className="max-w-72"
      label={t(
        "Agent does not recognize this condition yet. It can still be saved, but it may not match unless the runtime provides it.",
      )}
    >
      <span
        role="img"
        tabIndex={inSelect ? undefined : 0}
        aria-label={label}
        className={cn(
          "absolute top-1 grid size-5 place-items-center rounded-sm text-warning",
          inSelect ? "right-7" : "right-1",
        )}
      >
        <Icon name="triangle-alert" className="size-3.5" />
      </span>
    </Tip>
  );
}
