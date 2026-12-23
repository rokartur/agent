# Instructions, search and MCP

## Changes for existing users

One WebSearch call may make eight paid Anthropic searches. To change that, set `web_search_max_uses` in `~/.agents/settings.json`, for example `"web_search_max_uses": 5`. WebFetch runs locally and can open a URL the model constructs.

When project instructions import files outside the project, Agent lists them at start and asks once per project, like Claude Code. The answer is saved under `external_imports` in `~/.agents/settings.json` and also covers imports added later. Global instructions import any file without asking.

After a no, **/memory → Instruction sources** can still allow a single import. Select the import, check both paths, then press **a** to allow that source file to import that target in this workspace until exit. Ignore the row to leave the import out. Approval does not grant access to the rest of the folder.

## Check the active instructions

Agent loads global instructions and then walks down the ancestor directories to the working directory. A Git boundary does not stop that walk. For Claude instructions, the filesystem root is skipped unless you start there. Choose the sources in **/settings → Skills, instructions & memory source**.

For example, start in `3D/tablet` with `3D/CLAUDE.md` containing this line.

```md
@.claude/skills/project-3d/SKILL.md
```

With a Git root in `3D`, the import loads automatically. Without Git, the project starts in `tablet`. Answer **y** to the question at start, then look for **imported** below the parent in **/memory → Instruction sources**. Non-interactive runs use the saved answer; without one they skip external imports and report skipped imports on stderr at startup and when tools discover them later.

The source list shows the last prompt build and instructions delivered during the session. **Available** means a skill is listed for the model. **Manual read** means Read succeeded for that skill file. If a batch includes a missing file, only the successful reads appear here.

When a tool discovers new instructions, writes under those instructions wait until the model receives the results of the batch. The model can then retry the edit. This also applies when creating a directory in an additional workspace. After approving a nested import, read a file in that directory again to load the updated rules.

New session records save source paths and statuses alongside tool results. Resuming restores this list without granting access to external files. Earlier versions did not record this information, so older sessions can have an incomplete list.

Optional entries in `~/.agents/settings.json` can exclude instruction files and imports.

```json
{
  "instruction_excludes": ["vendor/**", "legacy project/**"],
  "claudeMdExcludes": ["packages/archive/**/CLAUDE.md"]
}
```

The first list applies to both sources. The second applies only to Claude instructions and their imports. Copy any desired patterns into Agent settings explicitly. Use absolute paths or patterns relative to the project root, or to your home directory for global instructions. Both slash styles work. A single star matches within a path component and a double star crosses directories. These settings control automatic loading, not tool permissions.

## Search and page fetching

| Tool | What to expect |
| --- | --- |
| Native web_search | The transcript identifies Anthropic or Codex. The optional positive integer `web_search_max_uses` applies to Anthropic requests, including compatible pool requests. A turn can make several requests. Without the setting the limit is eight. Set `native_web_search` to `false` to use only local search. |
| Local WebSearch | SearXNG or DuckDuckGo. Up to eight queries per call, five results per query by default. Use `domainFilter` with `["example.org", "-old.example.org"]`, `recencyFilter` for day, week, month or year, `category` (SearXNG only) for results such as news or science, and `includeContent` to fetch pages with permission. |
| Local WebFetch | Can construct a URL such as `https://www.printables.com/search/models?q=tablet%20stand`. Permissions and destination checks still apply. HTTP redirects are checked at each hop. A login page or HTTP 401/403 can mean the page requires credentials. Agent does not use your browser login. |
| GetSearchContent | Retrieves stored results by responseId without another HTTP request. Repeating an ordinary HTTP fetch makes another request. The session keeps the last 20 stored responses. |

When native search is refused, Agent can retry with the local tool. A refusal on Anthropic leaves native Codex search available and vice versa. Native citations come from the provider. For local search, use the result links and check the page for the passage you want to cite. Snippet length and the number of searches are separate limits.

## Playwright and MCP

Instructions that mention Playwright do not start a server. Agent does not copy Claude Code's private MCP configuration. For a shared project server, put the following in `.mcp.json` in the directory where you start Agent. For a personal server across projects, put the same entry in `~/.agents/mcp.json`. Pick one location.

```json
{
  "mcpServers": {
    "playwright": {
      "command": "npx",
      "args": ["@playwright/mcp@latest"]
    }
  }
}
```

This example requires Node.js and npx. Review the package and configuration before approving the project server. Open **/mcp** to check the files in load order, approval, connection status and tool count. Agent reads the personal file first, then `.mcp.json`, then `.agents/mcp.json` in the working directory. If you start in a subdirectory, its parent’s MCP files are outside this lookup. A later command or URL replaces the previous launch configuration. Use **r** to reconnect.
