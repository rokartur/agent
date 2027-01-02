---
status: accepted
---

# A linked computer changes this one's settings only with a right of its own, from a closed list, checked here

ADR 0009 kept the owner's settings local. An owner with several computers then sets the same thing on each of them by hand. T3 Code's settings page applies a change to all environments, one environment, a project or a checkout. The owner decided on 2026-12-22 that ADE does the same over linked environments. This changes that one sentence of ADR 0009. Paired devices, browsers and outside apps still reach no settings.

**The right.** The owner of the computer that is changed gives it with the invitation (`May change this computer's settings`), off by default. It is kept with the link (`Inbound::settings`) beside its access and says nothing about the other direction. A link made before has none, and one made by asking the other computer to link back gets none. The owner can take it back at any time. To give it, they make a new code: as with scopes, a link means what was agreed when the code was shown.

**The list.** Two routes on client access's listener, `settings` and `settings-set`, read and change the keys of one closed list (`linked_hosts/settings.rs`). A key that is not on it is neither shown nor taken. An agent's program path, launch arguments and environment, every folder and what only a window reads are not on it at any access.

**The level.** The link's access limits the right:

| Access | What it may change |
| --- | --- |
| Read only | Nothing. It reads the list. |
| Supervised, Auto-accept edits, Auto | Plain preferences. It may turn agent browser access and the preview tunnel off, and set an agent's starting mode no looser than the link's own. |
| Full access | Also environment variables, setup and cleanup scripts, project scripts, files shared with worktrees and MCP servers. It may turn agent browser access and the preview tunnel on. |

**Who checks.** The computer that is changed checks the right, the list, the level and secrets, then writes with the functions its own window uses, so its managed policy and the validation of a value are the same as for a local change. The body of a request can take long to come, so the link, its right and its access are checked again just before the write, and before the list is answered: what the owner took back meanwhile no longer changes or shows anything. The other window shows what it was told and locks what would be refused, which is a courtesy and not the check.

**The devices.** The same right opens two more routes: `clients` lists the devices paired with that computer, without tokens, addresses or permissions, and `clients-revoke` revokes one of them, which also needs full access. A link cannot revoke itself there. Agent keeps no key that names a device on every computer, so the window matches them by name, kind and what the device called itself. An offline computer is reported as not revoked, and nothing is queued for it.

**Secrets.** A view says that a variable is set and masks its value. An MCP server shows only its name below full access. With full access it also shows its host or its program, never the path and query of a URL or the arguments of a command, where services put keys. Of a script a link below full access learns only that it is set. A link with full access reads it, so that it can be edited, with the values of variables, flags and parameters named like a secret masked. Text that looks like a secret is refused before it is sent, and again by the computer that receives it, which takes environment variables only as typed text, where each is checked by its name. A reference (`keychain:`, `op://`) names a secret of that computer and is taken.

**Several computers.** The window asks each computer itself and makes one change on each, once. There is no coordinator and no queue. A computer that is offline, refuses or runs an older version keeps its values, and the page names it and the reason. A project is the same on two computers when its repository's remote and its folder in it are the same. A folder without a remote stands alone.

**The window and the computer.** A setting belongs to the window when nothing but a window reads it and it is about the window itself, and to the computer otherwise. The window's are in its own storage (`agent.settings.device.v1`), the computer's in `settings.json` and its project records, and only the computer's have a scope. Two keys were in the wrong place, `language` and `thread_details`. At start the window moves each once: it takes the value unless it has one of its own, reads it back, and only then removes it from `settings.json`. What an organization's policy sets is not moved. Three keys only a window reads stay with the computer. `favorite_models` names agents and models of that computer, and T3 Code keeps its favorites in the server settings too. `enter_sends` and `tool_calls` can be set for a project, which only the computer's records hold, and a window has a send key of its own over the first. They are not on the closed list.

The cost: a full access link with this right can put a command into another computer's scripts or MCP servers, so losing one computer reaches further than before. Full access could already run commands there through an agent, but these changes last after the link is gone. The closed list has to be extended by hand for each new key, and a key nobody adds cannot be changed from elsewhere. Several computers can end up different after a partial failure, and the owner has to notice and repeat the change. Recognizing a secret by its name or shape misses some, in a script and in the address of an MCP server that is added from here. An earlier version of ADE started on the same computer after the move no longer finds the language and the card's choice in `settings.json`, and shows its defaults.

## Considered options

- Let every link with full access change settings: no new right, but links made before would gain one their owner did not agree to.
- A switch on an existing link that gives the right: less pairing, but the link would then mean more than what was agreed. Taking the right away has no such problem, so that has a button.
- Synchronize `settings.json` between the computers: one file to edit, but it holds folders, programs and secret references that are true on one computer, and two offline edits need merging.
- Keep a change for a computer that is offline and send it later: fewer differences, but it would arrive behind the owner's back, perhaps over a newer choice made there.
- Undo a change on the others when one fails: all or nothing, but the undo can fail as well, and a computer that is off would block every change.
- Send the whole settings view and hide what is not allowed in the window: less code, but the other computer would hold data and accept changes that only a page keeps in check.
- Move every window preference into `settings.json`, so that all of them can be applied to all computers: one place, but the size of the text and the language are matters of one screen, and a phone or a second computer would change them for the first.
