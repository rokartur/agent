// The edits the condition builder makes to a `when` expression, after WhenExpressionBuilder in T3 Code's
// KeybindingsSettings.tsx at 3f4e5a2. Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import type { WhenNode } from "./keys-rules";

export type Operator = "and" | "or";
/** A condition or its opposite, which the builder draws as one row. */
export type Condition = { name: string; negated: boolean };

/** A row whose condition is still to be picked: drawn, never saved. */
export const UNSET: WhenNode = { type: "identifier", name: "" };
const DEFAULT: WhenNode = { type: "identifier", name: "terminalFocus" };

export const defaultGroup = (operator: Operator): WhenNode => ({
  type: operator,
  left: DEFAULT,
  right: { type: "not", node: DEFAULT },
});

export function conditionOf(node: WhenNode): Condition | null {
  if (node.type === "identifier") return { name: node.name, negated: false };
  if (node.type === "not" && node.node.type === "identifier") return { name: node.node.name, negated: true };
  return null;
}

export function conditionNode({ name, negated }: Condition): WhenNode {
  const node: WhenNode = { type: "identifier", name };
  return negated ? { type: "not", node } : node;
}

/** What `a && b && c` joins: the rows of one group. */
export function membersOf(node: WhenNode, operator: Operator): WhenNode[] {
  return node.type === operator ? [...membersOf(node.left, operator), ...membersOf(node.right, operator)] : [node];
}

export function joined(members: readonly WhenNode[], operator: Operator): WhenNode | undefined {
  let group = members[0];
  for (const right of members.slice(1)) group = { type: operator, left: group!, right };
  return group;
}

/** The expression without the rows that still have no condition. */
export function withoutUnset(node: WhenNode | undefined): WhenNode | undefined {
  if (!node) return undefined;
  if (node.type === "identifier") return node.name ? node : undefined;
  if (node.type === "not") {
    const inner = withoutUnset(node.node);
    return inner && { type: "not", node: inner };
  }
  const left = withoutUnset(node.left);
  const right = withoutUnset(node.right);
  return left && right ? { type: node.type, left, right } : (left ?? right);
}
