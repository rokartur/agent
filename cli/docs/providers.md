# Providers and accounts

`api/mod.rs` owns one `Client`. Clones share the account list, the usage cache and the current pick. The request shape is Anthropic Messages everywhere; `api/codex.rs`, `api/openai_chat.rs` and `api/copilot.rs` translate it on the way out and the stream on the way back.

| Provider id | Auth | Code |
|---|---|---|
| `anthropic` | OAuth as Claude Code, or a saved key | `api/oauth.rs` |
| `openai-codex` | ChatGPT OAuth, or a saved OpenAI API key | `api/codex.rs`, `api/oauth.rs` |
| `openrouter` | `OPENROUTER_API_KEY` or a saved key | `api/openai_chat.rs` |
| `github-copilot` | device flow, short-lived Copilot token | `api/copilot.rs` |
| `xai-grok` | xAI OAuth or saved key | `api/xai.rs` |
| `usagefleet` | Usagefleet pool device token | `api/accounts.rs`, `api/mod.rs` |
| custom | `custom_providers` in settings: a `PRESETS` name, or `base_url` plus `api_key_env` | `api/models.rs`, `api/openai_chat.rs` |

See `PROVIDERS` and `PRESETS` in `api/models.rs` for the live built-in provider list and OpenAI-compatible custom-provider presets. Ollama and LM Studio need no API key. The 302.ai variable starts with a digit. In bash and zsh pass it to the process with `env 302AI_API_KEY=… agent`.

## Accounts

`~/.agents/accounts.json` (`api/accounts.rs`): every saved account in priority order per provider, with its secret. A provider's subscriptions go before its API keys, whatever their order in the file. `/account` lists them in that order and Shift+↑↓ moves the selected one (`Client::move_account`). Writes go through a 0600 temp file and a rename, under `<path>.lock`, so two agent processes saving at once keep each other's accounts. OpenRouter and the custom providers fall back to their environment key when no key is saved. OpenRouter's models appear only with a key. Anthropic uses accounts saved through `/login`.

An API key saved under a `PRESETS` name, such as `"openai": [{"name": "work", "type": "api_key", "key": "…"}]`, turns that provider on without a `custom_providers` entry. `/login` and ADE's Settings → Providers write these. Several keys of one provider fail over in order like other accounts (not with `accounts.switch_at_percent` at 0), and each lists its own models. A `custom_providers` entry of the same name keeps its own `base_url`, and the saved keys go there.

OAuth accounts report subscription windows (5h, 7d) in percent; `/usage` and `/account` show them. API keys have none. `~/.agents/cache/account-usage.json` (`api/account_usage.rs`) shares the last known windows between agent processes, with what each API key spent per day; `agent --account-usage` prints both as JSON for ADE.

`agent --login-stdio` (`api/login.rs`) signs a Claude, ChatGPT, GitHub Copilot or Grok subscription in for ADE's Providers dialog. Stdin gets `{"provider":…,"name":…,"replace":…,"method":…,"host":…}`, stdout answers `{"url":…,"code":…}`, and the second line of stdin is Claude's `code#state`, or the localhost address ChatGPT's page could not load. `method` picks another way in: `console` saves an Anthropic Console API key, `sso` opens Claude's single sign-on, and `enterprise` signs Copilot in at `host`, a `<company>.ghe.com` kept as the account's `enterprise`. The tokens are saved by the CLI and never printed.

An OpenAI API key (`/login`, API key, OpenAI) is an `openai-codex` account, so failover moves a turn from a ChatGPT subscription over its limit to the key. It sends the same Responses body to `{OPENAI_BASE_URL}/responses` (default `https://api.openai.com/v1`) with the key as Bearer, and images to `/images/generations` and `/images/edits`. OpenAI's `GET /models` lists embedding, audio and image models and no sizes, so the catalog keeps only the ids a ChatGPT login lists or OpenRouter lists with tool calling as `openai/<id>`, at OpenRouter's sizes; the key's list fails to load when OpenRouter's does.

A usagefleet pool (`Secret::Pool`, `"type": "usagefleet"` with `url` and `token`) is a `usagefleet` account, its models `usagefleet/<provider>/<id>`. Its catalog is the server's OpenAI model list, which names only the providers with an account in the pool; Claude models then take their context window from the Anthropic list (`anthropic-version`). Claude requests go to `{url}/api/v1/pool/v1/messages`, GPT and Grok ones to `{url}/api/v1/pool/v1/responses` as Codex or xAI Responses bodies, all with the device token as `x-api-key`. The server spreads them over the subscriptions connected to it and answers with the windows of all of them together plus `x-usagefleet-pool-accounts`, so two subscriptions at 40% read "80% of 200%". `x-session-id` keeps one agent process on the subscription that holds its prompt cache. Such an account skips headroom and `ANTHROPIC_BASE_URL`. A server that takes gzipped bodies and message threads says so in `x-usagefleet-pool-accepts: gzip, message-threads` on every answer, the model list first (`Client::keep_pool_accepts`). Until this process sees that header, and from an older server that never sends it, a request goes plain with the whole conversation. A 400 or 415 to a gzipped body without the header means an older server took over: the request goes again plain and whole, and this process sends that pool no more gzip. The 32 MB limit counts the plain body.

### Antigravity

Antigravity's models run through Google's `agy acp` (`api/antigravity.rs`), never through its API. ADE writes the accounts to `~/.agents/antigravity.json`; without that file the CLI uses the sign-in `agy` already has. They are in a file of their own because an older CLI refuses an `accounts.json` with an entry type it does not know.

```json
{"enabled": true, "accounts": [{"name": "work", "home": "/path/to/profile"}, {"name": "agy"}]}
```

- `home` is the account's own profile folder. An entry without it is the sign-in of `agy` itself.
- `key` is a `keychain:<service>` or `op://…` reference, never a key. The CLI reads it when it starts `agy` and gives it to that process only.
- `"enabled": false` hides Antigravity's models.

The CLI reads the file again before each Antigravity request, so a removed account or a turned-off provider counts from the next one. Without any account left, requests use the sign-in of `agy` itself; only `"enabled": false` stops them, as does a file that cannot be read.

A turn that runs out of quota before it streamed or ran anything continues on the next account. Otherwise the account counts as limited for `AGY_LIMITED_FOR` and the next message goes to another one. With `accounts.switch_at_percent` at 0 requests stay on the pinned or first account.

## Choosing an account, failover

`send_on_account` loops until one attempt returns:

1. `choose` picks the pinned account while it is under its percent and not rate-limited, else the first such account by `accounts.start_on`, else what `accounts.when_all_over_limit` says (`least-used`, `block`, `other-provider`).
   - The percent is `accounts.switch_at.<provider>.<name>`, else `accounts.switch_at_percent`. A shared 0 turns switching off for every account.
   - `start_on` is `order` (the default account, else the first), `soonest-reset` or `least-used`. The last two ignore `accounts.default`, and a session then keeps its account until the percent, because each move loses the prompt cache.
2. A failed token refresh or a quota error (429) marks the account limited for `LIMITED_FOR` and moves the request to the next account, once per account per request.
3. `other-provider` with every account over limit moves the request to `accounts.fallback_model`, which must name another provider's model.
4. A Codex `service_tier` rejection, or a Claude one that names `speed` (Claude Opus 5.6 has no fast mode), retries once without `speed`.
5. A reply that already streamed text to a `--print` stdout is not retried: the text cannot be taken back.

A `--account p=name` flag or `/account` pins one account for the session; the last account used per provider is saved in the journal so a resume keeps it.

## Models

`load_catalog` fetches each provider's model list once per start and `/model` filters it. Without a saved `model` a session starts on `claude-opus-5-6`; when no account lists it, on `claude-opus-5-5`, else on the first model an account lists, and a notice says so. A saved `model` stays. Anthropic serves `claude-opus-5-6` only to organizations with 30-day data retention; another one gets the API's error and can pick a model in `/model`. `context_windows` in settings overrides a model's window by provider or by `provider/model`; `/context-window` sets it for the session. `pinned_models` go first in `/model` and `Ctrl+P` cycles them.

## Headroom

With `headroom` on, requests go to a `headroom proxy` instead of the provider, `HEADROOM_URL` locally. `headroom_url` names a remote one; `headroom_token` is sent as `x-headroom-proxy-token`, the header headroom requires off loopback, and the proxy strips it before forwarding. The agent installs and syncs the local service at start (`headroom.rs`) only when `headroom_url` is empty; `headroom_env` is the service environment the sync enforces.

## Message threads

With `message_threads` on and no proxy in front of `api.anthropic.com` (no headroom, no `ANTHROPIC_BASE_URL`), the Anthropic turns of a session go in a message thread (beta `message-threads-2026-08-12`). The API keeps the conversation, so a turn sends only the messages after the last reply. Claude turns on a usagefleet pool do the same when its server takes threads, whatever headroom or `ANTHROPIC_BASE_URL` say; the pool answers `thread_not_found` when it moved the session to another subscription. The `Agent` holds one `MessageThread` per session. `/btw`, compaction summaries and any request that clears tool results send without one: the API refuses a thread with a `clear_tool_uses` edit.

`MessageThread::continue_request` sends a continue only when all of these are true: the messages are the held ones plus new user messages, every other field (model, thinking, effort, system, tools, speed) is unchanged, the account is the same, and the last reply came less than `THREAD_IDLE` ago. Otherwise the turn creates a new thread: after compaction, a rewind or a model change, for example. A reply that ends in `refusal`, `pause_turn`, `max_tokens` or an abort is not continued. On OAuth the Claude Code identity block goes only in the create, because a continue sends no system.

A continue that fails with a code in `THREAD_LOST`, or with a 400 that names no code, sends the whole conversation again as a create. After `thread_unsupported_request`, a 404 on the first continue after such a replay, or a create 400 without a code that the same turn without a thread then passes, the session sends its turns on that model without a thread until the next compaction. A create 400 that the plain turn gets too is the request's own error, and threads stay on.

## Cost

`agent/usage.rs`. OpenRouter replies carry what was billed (`billed`) and that reported amount always wins; other providers are priced as catalog list-price estimates (`models::price`, accounting for `long_prompt` tiers and 1h cache writes at 2× input). When a model has neither a reported `billed` amount nor a catalog price, cost is omitted (`None`) rather than shown as `$0`.

## Routing, cache TTL, local persistence and data destinations

- **Native HTTP vs external CLI execution:** `anthropic`, `openai-codex`, `openrouter`, `github-copilot`, `xai-grok`, `usagefleet` and `custom_providers` are called over HTTP by `agent`'s own `api::Client`; no `claude` or `codex` binary runs a turn. Two providers are reached only through their own CLI, when it is installed: `antigravity` through `agy acp` and `muse-code` through `muse`. They sign in and connect by themselves. Selecting a different model switches the destination provider, auth account, and wire translation (`Anthropic Messages` vs `Codex`/`xAI Responses` vs `OpenAI Chat`).
- **Data destinations per feature:**
  - Model turns go to the selected provider's endpoint or the `usagefleet` pool URL. `ANTHROPIC_BASE_URL`, `CHATGPT_BASE_URL`, `OPENAI_BASE_URL`, `OPENROUTER_BASE_URL` and `OLLAMA_BASE_URL` name another one. With `headroom` on, Anthropic and ChatGPT turns go to its proxy (`HEADROOM_URL` or `headroom_url`).
  - Short requests of their own go to the provider of `small_model`, or of the session's model without one: the session's title, the next-prompt suggestion, the summary of a long transcript of a video, and the auto-mode reviewer (`reviewer_model` when set). They hold part of the conversation or the call to judge.
  - The summary of the conversation, for a compaction, `/handoff` or a rewind that summarizes, goes to the same small model only when its context window is at least as large as the session's. Otherwise the session's own model writes it (`Agent::summary_request`).
  - Web search uses the provider's native search when supported, or local/configured SearXNG / DuckDuckGo fallback (`tools/web/`). `WebFetch` requests the page itself.
  - `ImageGenerate` sends the prompt and any source images to the account that has the image model. Speech is transcribed on this computer.
  - Sign-in and usage windows are asked of the account's own provider. An MCP server or a plugin gets what its tools are called with.
  - Downloads carry no conversation: model lists (OpenRouter's also gives prices for other providers' models), releases, bundled plugins and the ponytail and caveman rules from GitHub, and the speech models from Hugging Face.
  - Session journals, usage logs, snapshots, accounts, and history are persisted locally under `~/.agents/` (with `0600` permissions for `accounts.json`, `settings.json`, the journals and the prompt history). `agent` sends no built-in product telemetry; optional Usagefleet uploads run only when the `usagefleet` plugin/account is configured.
- **Compaction, idle behavior and cache TTL:**
  - `condense` advances the cleared-tool cut (`cleared_through`) only when the prompt cache is cold (`cache_ttl` elapsed since the last reply), keeping warm-cache prefixes stable (`agent/condense.rs`).
  - Anthropic `message_threads` continue only within `THREAD_IDLE` when model, thinking, effort, system, tools, speed, and account are unchanged; compaction, rewind, or model/account switches start a fresh thread.
  - With `auto_compact` on, a session of 100k tokens or more that got no prompt for an hour after its last reply is summarized once (`Agent::compact_idle`), so the next prompt does not read the whole history again at full price. A resumed session is not: it shows a notice instead.
  - Idle session servers with no attached terminals, active turn, or background work exit after `unload_idle_sessions_after_minutes` (default 30, `0` disables). Sessions started with `StartSession` stay until they are stopped.
