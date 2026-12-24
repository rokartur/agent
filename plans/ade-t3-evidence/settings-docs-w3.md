# Ustawienia terminala i wątku, klucz OpenAI, zmienne wewnętrzne, granice migracji i panel agentów

Wiersze: SET-54, SET-55, SET-56, SET-57, SET-58, PRV-14, ENV-09, DOC-09, DOC-10, DOC-11, AUTO-17
Data: 2026-12-23
Rewizja: gałąź ade-w3-tools na bazie `82760c12`, kod programu z commitów `b319f472`–`9eacb2a4`, po przeglądzie `68382a89`–`d7951468`. ADE 0.1.138, Agent CLI 0.1.160.

Test: Pliki i nazwy testów są w sekcjach wierszy. Okno: podpisana wersja debug na Studio (macOS ARM64), `bunx playwright test` z `ADE_E2E_PORT=48200`. CLI: `cargo nextest run --locked` w `cli/`. Próby skryptem: `agent` w katalogach domowych na czas próby.

Wynik: Wszystkie próby na macOS zaliczone. CLI: 1420 testów, 5 pominiętych. Biblioteki i aplikacja (`ade`): 2657 testów, 10 pominiętych. W oknie: testy nazwane niżej. ENV-09 ma też testy na Windows w CI.

Po poprawkach z przeglądu CLI: 1421 z 1422 testów, 5 pominiętych. Padł `a_hung_mcp_server_delays_only_the_first_prompt_and_the_user_learns_of_it` (3,14 s przy limicie 3 s, obciążone Studio); uruchomiony osobno przeszedł. W oknie powtórzono SET-55 i `/trust`, oba zaliczone, a skrypt próby powtórzył SET-54 i DOC-09 bez błędów. Pozostałych testów okna nie powtarzano.

Studio było w tym czasie mocno obciążone. W pierwszych przebiegach część innych testów okna padła, prawie zawsze na limicie 10 s, jaki Chromium ma na zamknięcie (zob. `teardown.md`). Po powtórzeniu wszystkie przeszły oprócz dwóch, które nie należą do tych wierszy: „Stop closes a pending AskUserQuestion request once and runs the queued turn” i „SES-01: the CLI receives several GUI choices in schema order and a typed answer once” oczekują starej odpowiedzi i starego formatu `AskUserQuestion`.

Pliki użyte w próbach (SHA-256):

- `Agent.app/Contents/MacOS/ade-tauri`: `da60da51c6f30d698f8fa31b33c785b31bdd2e48cfeb7a81ddd5c3112439ed48`
- `cli/target/debug/agent`, macOS: `97f50461a845d29bab508fdbace2740dfeab8d8e3fb24c6b740e90689261a47a`
- po przeglądzie: `ade-tauri` `1e6f9fd8102af3773a3b7148ad917768918b45a48d18b1db9cf9d6ab1e163f20`, `agent` `25db3221dfe53965820cfff44d984985e8d0d72d34d3a799a2793bcd2d41f9c8`
- wcześniejsze wersje CLI z tej gałęzi: `939a2db07696aa1ee574783d73f6e23d24e6204c58c3e5cbf953a90356b5e5cd` w próbie serwera z AUTO-17 i w testach okna z DOC-09–DOC-11, `4c775e89ffac0bcf8adaf29654d6992b70588f239fe9858e1a00161d625fd037` w ostatnim przebiegu SET-55, SET-56, SET-57 i AUTO-17

Symulowane były modele i konta: lokalny serwer HTTP zamiast Anthropic, OpenAI i OpenRouter. Klucze były wymyślone. CLI, okno, serwer sesji, terminal, pliki, repozytorium Git i katalog domowy były prawdziwe. W próbach terminala schowek zastąpił skrypt `pbcopy`, który zapisuje tekst do pliku. Okna na Linuksie i Windows nie uruchomiono.

## SET-54

Wiersz: SET-54
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- Skrypt próby w prawdziwym TUI: pseudoterminal, który odpowiada na pytanie o położenie kursora, oraz tmux.
- `cli/src/tui/client.rs`: `parse_dsr_column_detects_ambiguous_wide_advance`, `ambiguous_probe_queries_the_cursor_only_where_the_answer_is_read`
- `cli/src/tui/render.rs`: `ambiguous_wide_and_ascii_glyph_modes`
- `cli/src/tui/tests/view.rs`: `ascii_glyphs_leave_no_symbol_in_an_animation_a_panel_or_a_cut_row`

Wynik: Zaliczone. Kroki:

- Terminal dostaje pytanie, jak szeroki jest znak „•”. Gdy odpowiada, że jedną kolumnę, linia bloku kodu ma 96 znaków „─”, a górna krawędź ramki stanu 17. Gdy odpowiada, że dwie, linia ma 48 znaków, a krawędź 9, więc obie zajmują tyle samo miejsca.
- `unicode` rysuje 96 i 17 znaków także wtedy, gdy terminal odpowiada „dwie”.
- `ascii`: linia ma 96 znaków „-”. Ekran startowy, wszystkie animacje oraz ekrany `/settings`, `/model` z przypiętym modelem, `/usage`, `/stats`, `/permissions`, `/theme` i `/help` mają same znaki ASCII. Tekst odpowiedzi modelu i plików z literami spoza ASCII zostaje bez zmian.
- `/model` otwarty nad rozmową przyciemnia jej wiersze, zamknięcie przywraca kolory. `AGENT_DIM_BEHIND_DIALOGS=0` i `dim_behind_dialogs: false` zostawiają je jasne. Z dwóch terminali przy jednej sesji przyciemnia się tylko ten bez zmiennej.
- Odpowiedź z U+200B i U+202E ma na ekranie i w skopiowanym tekście `pearU+200BplumU+202Eend`. Z `AGENT_SHOW_HIDDEN_CHARACTERS=0` kodów nie ma w żadnym z nich.

Próba znalazła dwa błędy, oba naprawione. W terminalu z szerokimi znakami krawędzie ramek były dwa razy szersze od ich wierszy. W trybie `ascii` zostawały ramki, romb, gwiazdki animacji i inne symbole. Pilnuje tego `cli/src/tui/tests/app.rs`: `a_paste_tag_previews_its_text_and_a_double_click_expands_it`.

Przegląd znalazł kolejne znaki w trybie `ascii`: „›” w `/settings`, „★” przy przypiętym modelu, „⋄” w animacji `diamond` i „↗” przy odnośniku. Przy poprawce znalazły się też „…” na końcu uciętego wiersza i paski wykresów, a miniatura obrazu i wywołania ze skryptu Code szukały wiersza po znaku „⎿”, którego w tym trybie nie ma. Wszystko naprawiono i pilnuje tego test w `view.rs`.

## SET-55

Wiersz: SET-55
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `ade/web/e2e/serve.e2e.ts`: „SET-55: an edit's diff shows under its closed call with inline_diffs=true” i „…=false”
- `ade/web/src/thread.test.ts`: „an edit's output is a diff only when every row has a mark and an anchor”, także z U+2028 i samotnym CR w wierszu
- `cli/src/tui/tests/transcript.rs`: `edit_shows_compact_inline_diff_by_default_and_collapses_large_diffs`
- `ade/core/src/agents/acp.rs`: test ustawień transkryptu z `inline_diffs` i bez niego

Kroki: Model czyta plik i zamienia jego jedyny wiersz na 20 nowych. Użytkownik zgadza się na edycję i rozwija „Worked for”.

Wynik: Zaliczone. Wcześniej okno nie znało ustawienia. Teraz CLI podaje je w ustawieniach transkryptu, a okno bierze diff z wyniku edycji, tak jak terminal. Pod zamkniętym wywołaniem jest 14 pierwszych wierszy i przycisk „+N lines”, który otwiera resztę w karcie. Przy `inline_diffs: false` diffu nie ma. Dotyczy to `Edit`, `ReplaceLines` i `InsertLines`; `Write` nie zwraca diffu, więc go nie pokazuje także terminal. Po zakończeniu tury wywołania są zwinięte pod „Worked for”.

## SET-56

Wiersz: SET-56
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `ade/web/e2e/prompt-suggestion.e2e.ts`: „SET-56 an Agent session's own small model suggests the next prompt; Tab takes it and Esc refuses it” i „SET-56 prompt_suggestions off in Agent's settings asks no model for a suggestion”
- `cli/tests/serve/mod.rs`: `a_window_asks_for_the_next_prompt_after_its_turn_and_nobody_else_sees_it`
- `cli/src/tui/tests/app.rs`: `prompt_suggestion_renders_as_dim_ghost_and_tab_accepts_or_esc_dismisses`, `prompt_suggestion_replaces_the_placeholder_until_dismissed`

Kroki: Tura kończy się w oknie przy pustym polu. Tab, potem Enter; po drugiej turze Esc.

Wynik: Zaliczone. Wątek Agenta w oknie nie miał podpowiedzi, bo dostawał ją tylko terminal. Teraz okno po swojej turze prosi serwer sesji o jedną podpowiedź (`prompt_suggestion`). Szary tekst pojawia się w pustym polu, Tab go wpisuje i niczego nie wysyła, Esc go usuwa. Druga podłączona strona nic nie widzi, a podpowiedź nie trafia do zapisu rozmowy. Przy `prompt_suggestions: false` model nie dostaje żadnego pytania.

## SET-57

Wiersz: SET-57
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `ade/web/e2e/agent-accounts.e2e.ts`: „Providers offers Agent and Antigravity only; API keys are added, ordered and removed”
- `ade/web/src/agent-accounts.test.ts`: „a provider's default account is used first, and its first one without a default”
- `cli/src/tui/tests/panels.rs`: `default_account_row_saves_the_picked_account_even_when_this_session_already_uses_it`; `cli/src/api/tests.rs`: `a_default_account_no_longer_saved_reports_the_first_one`

Kroki: Dwa klucze OpenAI w Ustawienia → Dostawcy. Pole „Default account for openai” wskazuje drugie konto, potem wraca do „Account order”.

Wynik: Zaliczone. Wybór zapisuje `accounts.default` w `settings.json`, a „Account order” go usuwa. Naprawiono oznaczenie „Used first”: było zawsze przy pierwszym koncie z listy, także wtedy, gdy CLI zaczynał od konta domyślnego.

## SET-58

Wiersz: SET-58
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- Skrypt próby w prawdziwym TUI (tmux): kolejne obrazy wiersza „Working” przez 2,5 s, gdy model nie odpowiada.
- `cli/src/tui/tests/view.rs`: `reduced_motion_wakes_a_working_session_once_a_second`, `reduced_motion_draws_again_at_once_when_a_second_passed_while_drawing`
- `cli/src/tui/server.rs`: `a_hello_says_whether_to_reduce_motion_and_an_older_one_asks_for_nothing`
- `cli/src/tui/motion.rs`: `a_variable_decides_before_the_system_and_ssh_leaves_the_system_out`, `a_system_that_does_not_answer_in_time_asks_for_nothing`, `gtk_and_kde_files_turn_animations_off`

Wynik: Zaliczone. Kroki:

| `reduce_motion` | Zmienne terminala | Różne obrazy w 2,5 s | Wynik |
| --- | --- | --- | --- |
| `off` | brak | 14 | rusza się |
| `on` | brak | 1 | stoi |
| `auto` | `REDUCE_MOTION=1` | 1 | stoi |
| `auto` | `PREFERS_REDUCED_MOTION=1` | 1 | stoi |
| `auto` | `REDUCE_MOTION=0`, `PREFERS_REDUCED_MOTION=1` | 14 | rusza się |
| `on` | `AGENT_REDUCE_MOTION=0` | 13 | rusza się |
| `off` | `AGENT_REDUCE_MOTION=1` | 1 | stoi |
| `auto` | `SSH_CONNECTION` | 14 | rusza się |
| `auto` | `SSH_CONNECTION`, `REDUCE_MOTION=1` | 1 | stoi |

Wspólny ekran: pierwszy terminal sam miał 14 obrazów. Po podłączeniu drugiego z `REDUCE_MOTION=1` oba miały po 1. Po odłączeniu drugiego pierwszy znów miał 14.

Ustawienia systemu na Studio nie zmieniano. Odczyt „Reduce motion” z macOS pokrywają testy jednostkowe.

## PRV-14

Wiersz: PRV-14
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `ade/web/e2e/serve-prv.e2e.ts`: „PRV-14: an OpenAI API key saved in Settings answers at OPENAI_BASE_URL, and a wrong one shows OpenAI's error”
- `cli/tests/serve/mod.rs`: `a_window_gets_the_new_model_list_once_an_account_changed_on_the_device`
- `cli/src/api/tests.rs`: `a_refused_model_list_gives_the_providers_reason_and_no_html_page`, `an_openai_api_key_lists_only_chat_models_with_router_sizes_and_sends_responses`, `an_openai_api_key_goes_to_the_openai_api_with_native_web_search`
- `cli/src/tui/login.rs`: `openai_key_is_saved_as_an_openai_codex_account`

Kroki: `OPENAI_BASE_URL` wskazuje lokalny serwer. W Ustawienia → Dostawcy użytkownik zapisuje klucz pod „OpenAI (Codex models)”, w otwartym wątku wybiera model `gpt-7` i pisze wiadomość. Potem dostawca unieważnia klucz i użytkownik pisze jeszcze raz. Na koniec usuwa klucz i zapisuje błędny.

Wynik: Zaliczone. Lista modeli i odpowiedź przyszły z adresu z `OPENAI_BASE_URL`, z zapisanym kluczem. Po unieważnieniu klucza rozmowa pokazuje zdanie dostawcy bez zmian. Błędny klucz pokazuje je przy liście modeli: „Model list request failed (401): Incorrect API key provided: …”.

Próba znalazła trzy braki, wszystkie naprawione:

- Ustawienia nie pozwalały zapisać tego klucza, choć `/login` w terminalu pozwalał.
- Otwarty wątek dostawał nową listę modeli dopiero po ponownym uruchomieniu. Dotyczyło to każdego dostawcy.
- Odrzucona lista modeli mówiła tylko „failed (401)”, bez zdania dostawcy.

## ENV-09

Wiersz: ENV-09
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `TMPDIR`: próba skryptem na macOS i `cli/src/tools/sandbox.rs`: `macos_seatbelt_allows_workspace_write_and_blocks_outside_write`
- `HOSTNAME`: próba skryptem w prawdziwym TUI i `cli/src/tui/file_links.rs`: `selects_hostname_policy_for_direct_ssh_and_legacy_conhost`
- `AGENT_RELOADED_FROM` (tylko Windows): `cli/tests/acp.rs`: `an_agent_started_by_a_reload_waits_until_the_previous_server_is_gone`; `cli/src/serve.rs`: `a_lost_terminal_follows_a_windows_reload_to_the_new_pid`
- `AGENT_TEST_SHIM` (tylko Windows): `cli/src/process/windows.rs`: `a_bare_name_starts_its_cmd_shim`

Wynik:

- `HOSTNAME`: przez ssh z `HOSTNAME=orchard` odnośniki do plików mają postać `file://orchard/…`. Bez ssh nazwa nie jest używana (`file:///…`). Przez ssh bez `HOSTNAME` odnośników do plików nie ma.
- `TMPDIR`: polecenie w piaskownicy macOS zapisuje w `TMPDIR`, a obok niego nie.
- `AGENT_RELOADED_FROM`: na Windows `/reload` uruchamia nowy proces i podaje mu PID starego; nowy czeka na jego koniec do 10 s (`cli/src/handover.rs`).
- `AGENT_TEST_SHIM`: ustawia i czyta tylko test nakładki `.cmd` na Windows. Program jej nie używa.

Trzy testy oznaczone „tylko Windows” przeszły na `windows-latest` w `cli.yml` 51495962497 (rewizja a63fd238). Cały przebieg skończył się tam jednym niezaliczonym testem spoza tego wiersza. Na macOS i Linuksie `/reload` zostaje w tym samym procesie, więc `AGENT_RELOADED_FROM` nie jest tam ustawiane.

## DOC-09

Wiersz: DOC-09
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- Skrypt próby: `agent -p`, `--json` i `--headless` z lokalnym serwerem modelu, który zapisuje całe żądania.
- `cli/tests/automation_contracts.rs`, `cli/src/agent/prompt.rs`, `cli/src/agent/memory.rs`, `cli/src/settings/tests.rs`
- `ade/web/e2e/agent-defaults.e2e.ts`: „SET-33–36: provider search limit, sources, memory and independent exclusions”; `ade/web/e2e/serve-controls.e2e.ts`: „/trust and /untrust gate project prompts, instructions, skills and edit hooks after a decline”; `ade/web/e2e/serve-panels.e2e.ts`: testy `/memory`

Wynik: Skrypt sprawdził 50 zdań tych rozdziałów (wspólnie z DOC-10 i `TMPDIR`), zgodnych z programem po poprawkach niżej. Nie obejmował pamięci niezaufanego projektu; przegląd znalazł tam zdanie niezgodne z programem. Kolejność i zastępowanie plików instrukcji, importy, zaufanie, `conflict_priority`, limity `MEMORY.md`, `allowed-tools` i `context: fork` w skillach, zestaw narzędzi, odmowy `Bash`, `Edit` i `Agent`, wyjście i kody wyjścia `-p`, `--json`, `--headless`.

Próba znalazła błąd programu, naprawiony: w uruchomieniu z `--trust` model widział skille projektu na liście, ale narzędzie `Skill` czytało zaufanie z pliku ustawień i zwracało błąd albo globalny skill o tej samej nazwie. To samo dotyczyło listy poleceń `agent acp --trust`. Pilnuje tego `cli/src/agent/tests.rs`: `skill_tool_only_expands_listed_scoped_and_enabled_plugin_skills`.

Poprawiono dokumenty tam, gdzie opisywały coś innego niż program:

- `configuration.md`: niezaufany projekt pomija też `swarm-prompt.md`, `.claude/skills/` i `.claude/commands/`. `AGENTS.override.md` zastępuje `AGENTS.md` obok siebie, więc plik zastępujący `CLAUDE.local.md` powinien zaczynać się od `@AGENTS.md`.
- `configuration.md`, granica zaufania: niezaufany projekt daje modelowi nie tylko pliki instrukcji, ale przy włączonej pamięci także `.agents/memory/MEMORY.md`. Zaufania wymagają również `.agents/agents/`, `.claude/agents/` oraz `hooks` z `.agents/settings.json` i `.claude/settings.json`. To samo poprawiono w `README.md` i `docs/features.md`.
- `tools.md`: parametr, którego narzędzie nie ma, daje błąd z jego nazwą. `subagent_type` przyjmuje tylko nazwy plików z `.agents/agents/` i `.claude/agents/`. Uruchomienia bez użytkownika nie dostają `AskUserQuestion`, `EnterPlanMode` ani narzędzi wymagających okna.
- `run-modes.md`: `--headless --parent` wymaga identyfikatora. W `-p` i `--json` pytanie o zgodę jest odrzucane i kończy pracę z kodem 0.

Druga próba skryptem, na nowym projekcie Git i z lokalnym serwerem modelu:

| Uruchomienie | `AGENTS.md` | `MEMORY.md` | `SYSTEM.md` | skill | hook z `.claude` | hook z `.agents` |
| --- | --- | --- | --- | --- | --- | --- |
| bez zaufania | tak | tak | nie | nie | nie | nie |
| bez zaufania, `memory_mode: false` | tak | nie | nie | nie | nie | nie |
| `--trust` | tak | tak | tak | tak | tak | tak |

Przy `context_source: ".claude"` treści `.agents/memory/MEMORY.md` w żądaniu nie było.

Naprawiono też program: w zaufanym projekcie start zgłaszał „ignored "hooks"” dla `.agents/settings.json`, choć te hooki działały. Pilnuje tego `cli/src/settings/tests.rs`: `a_trusted_project_layers_its_allowed_keys_and_can_only_tighten_permissions`, a zaufania hooków `cli/src/agent/hooks.rs`: `untrusted_project_hooks_are_listed_as_skipped_and_never_run`.

## DOC-10

Wiersz: DOC-10
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `ade/web/e2e/serve-prv.e2e.ts`: „PRV-04…” (agy i muse), „PRV-02, PRV-03, PRV-06…” (adresy z `*_BASE_URL`), „PRV-14…”
- `cli/src/agent/condense.rs`: `the_cut_moves_only_on_a_cold_cache_and_keeps_the_newest`; `cli/src/agent/tests.rs`: `idle_compaction_takes_a_large_session_an_hour_after_its_reply_and_never_a_resumed_one`; `cli/src/api/tests.rs`: `a_turn_in_a_thread_sends_only_the_messages_after_the_last_reply`, `a_thread_continues_only_an_unchanged_conversation_after_a_reply_the_api_keeps`; `cli/src/tui/tests/app.rs`: `an_idle_session_unloads_unless_start_session_started_it_or_the_setting_is_off`
- Skrypt próby: prawa plików w `~/.agents` po `agent -p`; prawdziwy serwer sesji z `unload_idle_sessions_after_minutes: 1`

Wynik: Zaliczone. Wszystkie żądania tury poszły do wybranego dostawcy. Dziennik sesji i `models.json` mają prawa 0600. Bez konta CLI kończy z kodem 1 i mówi to na stderr. Duża bezczynna sesja, wyładowanie, cięcie wyników i wątki Anthropic przechodzą w testach wymienionych wyżej.

Poprawiono w `providers.md`:

- Antigravity i Muse działają przez własne CLI (`agy acp`, `muse`). Dokument mówił, że żaden dostawca nie używa zewnętrznego programu.
- Adres zmieniają też `CHATGPT_BASE_URL`, `OPENAI_BASE_URL` i `OLLAMA_BASE_URL`. Headroom dotyczy tylko Anthropic i ChatGPT.
- Dopisano krótkie zapytania do małego modelu, obrazy, `WebFetch`, pobierane pliki, MCP i wtyczki.
- Dopisano streszczenie dużej sesji po godzinie bez wiadomości.
- Streszczenie rozmowy pisze mały model tylko wtedy, gdy jego okno kontekstu jest co najmniej tak duże jak okno sesji. W przeciwnym razie trafia ono do modelu sesji. Pilnuje tego `cli/src/agent/tests.rs`: `the_small_model_summarizes_only_a_session_that_fits_its_window`.

Listę adresów pobierania i zapytań pomocniczych sprawdzono w kodzie; nie łączono się z prawdziwymi usługami.

## DOC-11

Wiersz: DOC-11
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- Cele: `ade/web/e2e/serve-controls.e2e.ts`: „CHAT-62 /goal keeps working after a turn, pauses mid-stream, resumes and reports completion”, „/goal accepts a new objective and a resume command while a turn is running”; `cli/tests/serve/mod.rs`: `window_goals_can_change_during_a_turn_and_clear_does_not_reinterpret_a_saved_objective`; `cli/src/tui/tests/window.rs`: `a_window_can_pause_a_running_goal_without_steering_or_replacing_the_terminal_panel`; `cli/src/tui/tests/app.rs`: `enter_on_goal_shows_a_finished_goal_and_pause_leaves_it_finished`; `cli/src/agent/tests.rs`: `resuming_restores_the_latest_goal_and_plan_and_moving_resets_both_checkpoint_lists`
- Kopia i gałąź: `cli/tests/serve/mod.rs`: `a_terminals_clone_asks_again_and_hears_from_the_jobs_the_original_started`, `a_terminal_fork_keeps_the_earlier_thread_and_updates_the_attached_windows`, `session_actions_create_independent_threads_and_confirmations_belong_to_one_connection`; `cli/src/agent/rewind.rs`: `rewind_restores_shell_edit_and_keeps_concurrent_user_edit_while_clone_preserves_original`
- Przeniesienie: `cli/src/move_thread.rs`: `a_moved_thread_arrives_with_the_same_head_and_status` i odmowy; `cli/src/move_thread/scratch.rs`; `ade/web/e2e/environment-handoff.e2e.ts` z drugim komputerem uruchomionym lokalnie
- `/handoff`: `cli/tests/serve/mod.rs`: `handoff_replaces_the_session_and_replays_its_generated_prompt_once`

Wynik: Zaliczone.

- Naprawiono program: `/clone` w terminalu zachowywał odpowiedzi „nie pytaj ponownie”, choć dokument obiecywał czysty start, a okno już tak działało.
- Poprawiono tabelę w `sessions.md`: zadania w tle po `/clone` i `/handoff` działają dalej, `/move` wysyła tylko widoczne prompty i odpowiedzi, pomija pliki ignorowane i prywatne, a ponad 50 MB lub tekst podobny do hasła wstrzymuje przeniesienie. Dodano wiersz „Continue on another machine”.
- Poprawiono `run-modes.md`: `/goal stop` kończy cel, działająca powłoka, subagent, workflow lub pobudka wstrzymują następny prompt celu, a `/goal resume` wznawia go od razu.

## AUTO-17

Wiersz: AUTO-17
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `ade/web/e2e/serve-events.e2e.ts`: „AUTO-17 the Subagents panel follows agents that outlive their call, and a workflow with its phases”
- `ade/tauri/src/ipc/hibernate.rs`: `a_session_whose_agents_still_run_after_its_turn_stays_awake`, `held_workers_and_side_threads_protect_their_parents`
- `cli/src/tui/tests/app.rs`: `an_idle_session_unloads_unless_start_session_started_it_or_the_setting_is_off`
- Skrypt próby z prawdziwym serwerem sesji i `unload_idle_sessions_after_minutes: 1`

Kroki: Model uruchamia subagenta w tle i workflow `pear-harvest` z fazami Sort i Inspect, po czym kończy turę. Otwarty jest panel Subagents.

Wynik: Zaliczone. Po końcu tury panel pokazuje „Harvest report running” oraz „pear-harvest running · 0/1 agents” z agentem „Sort pears” pod fazą Sort. Gdy agent w tle odpowiada, jego stan zmienia się na „completed”, choć wywołanie skończyło się wcześniej. Workflow kończy z „completed · 2/2 agents” i agentem „Inspect pears” pod fazą Inspect.

Próba z serwerem: 80 s po odłączeniu ostatniego terminala, z jednym agentem w tle, serwer dalej działał. Po odpowiedzi agenta zakończył się po 60 s.
