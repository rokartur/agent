// Settings → Keybindings as T3 Code lists it: a page of Preferences right before Voice, at /settings/keybindings,
// found by T3 Code's search words, with a result for every command that lands on the command's row. The entry and the
// search rows follow apps/web/src/components/settings/settingsSearch.ts (`keybindings`, KEYBINDING_SEARCH_ITEMS and
// keybindingSearchAnchorId) at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
// The editor is keys-settings.tsx. keybindings.json is this computer's own file, so the page has no scope to pick.
import { msg } from "./internationalization";
import { COMMANDS, RULE_CONTEXT } from "./keys";
import { defaultRules, t3Key } from "./keys-rules";
import { KeybindingsSettings } from "./keys-settings";
import type { SettingsSectionDefinition } from "./settings-sections";

export const KEYBINDINGS_SECTION = "keybindings";

const ANCHOR = "keybinding-";

/** What a command's search result and a link to its row carry after `#`: T3 Code's keybindingSearchAnchorId. */
export const keybindingAnchor = (command: string) => `${ANCHOR}${command}`;

/**
 * The selector of the rows of the command `hash` names; null for any other hash. The editor marks each row with its
 * command and gives it no id.
 */
export function keybindingRowSelector(hash: string): string | null {
  if (!hash.startsWith(ANCHOR) || hash.length === ANCHOR.length) return null;
  return `[data-keybinding-row="${hash.slice(ANCHOR.length).replace(/["\\]/g, "\\$&")}"]`;
}

/**
 * Text the editor translates as it draws it and takes from its model: the names of its groups and what is wrong with
 * a condition. Marked here, so the catalogs carry it.
 */
export const KEYBINDING_MESSAGES: readonly string[] = [
  msg("Navigation"),
  msg("Threads"),
  msg("Composer"),
  msg("Terminal"),
  msg("Preview & diff"),
  msg("Appearance"),
  msg("Window"),
  msg("Other"),
  msg("Use variables with !, &&, ||, and parentheses."),
  msg("Use at most 256 characters."),
];

/** A result for every command: by its name, its id and its default keys as keybindings.json writes them. */
function commandSearchItems() {
  const defaults = defaultRules(RULE_CONTEXT);
  return COMMANDS.toSorted((left, right) => left.title.localeCompare(right.title, "en")).map((command) => ({
    id: keybindingAnchor(command.id),
    title: command.title,
    searchTerms: [
      command.id,
      ...defaults.filter((rule) => rule.command === command.id).map((rule) => t3Key(rule.stroke, RULE_CONTEXT.mac)),
    ],
    // After the rows of the pages, as T3 Code sorts them.
    secondary: true,
  }));
}

/** The section for the settings page. */
export const keybindingsSection: SettingsSectionDefinition = {
  id: KEYBINDINGS_SECTION,
  title: msg("Keybindings"),
  group: "preferences",
  icon: "keyboard",
  // T3 Code has it right before Voice.
  after: "diffs",
  aliases: ["shortcuts", "Shortcuts", "keyboard-shortcuts", "Keyboard shortcuts", "keys"],
  search: [
    {
      id: KEYBINDINGS_SECTION,
      title: msg("Keybindings"),
      searchTerms: [msg("keyboard shortcuts hotkeys commands bindings json")],
    },
    {
      id: "ade-navigation-keys",
      title: msg("Use ADE navigation shortcuts"),
      searchTerms: [msg("compatibility search workspace branch picker keys")],
    },
    ...commandSearchItems(),
  ],
  locate: (root, hash) => {
    const selector = keybindingRowSelector(hash);
    return selector ? root.querySelector<HTMLElement>(selector) : null;
  },
  render: ({ project }) => <KeybindingsSettings locked={!!project} />,
};
