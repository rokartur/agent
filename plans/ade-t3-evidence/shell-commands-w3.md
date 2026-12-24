# Komendy powłoki CLI, zadania i praca w tle

Wspólne dla wszystkich sekcji: ADE 0.1.138 i Agent CLI 0.1.160 z rewizji 3a7c5774, zbudowane na Studio (macOS ARM64). SHA-256 `Agent.app/Contents/MacOS/ade-tauri` `c59f723bee868a11d743b77ba3619c8bbc1dff359ed7aa33dc06fa4a391533ba`, `cli/target/debug/agent` `81bd1500e345a7415efec41c0e5556852056764261dfae5b8f57dccc037ae632`. Testy okna uruchamiają spakowaną Agent.app na tymczasowym HOME, a pliki `serve-*` także prawdziwe `agent serve` i terminal tej samej sesji. Atrapą jest model: lokalny serwer HTTP z gotowymi odpowiedziami albo wbudowany agent testowy (`--fake-agent`) w testach zadań, botów i pracy w tle. Żaden test nie użył konta ani sieci. Windows nie sprawdzano: testy dla `windows-latest` są wymienione w wierszach, które ich potrzebują.

Przebiegi:

- CLI: `cargo nextest run --locked` 1418 zaliczonych, 5 pominiętych; `cargo fmt --check` i `cargo clippy --all-targets --locked -- -D warnings` czyste. W pierwszym przebiegu padł raz niezwiązany `spinner::tests::a_closed_step_shows_its_mark_its_note_and_its_time`, zależny od czasu; w następnym przeszedł.
- ADE: `cargo nextest run --workspace --locked` 2661 zaliczonych, 10 pominiętych; clippy czysty. `ade/web`: vitest 3080 zaliczonych, 2 pominięte; tsc, oxlint i oxfmt czyste.
- Playwright na spakowanej aplikacji, pierwszy przebieg: 241 zaliczonych (z jednorazową próbą streszczenia trwającego 75 s), 8 niezaliczonych. Pięć z nich padło tylko przy zamykaniu aplikacji („teardown watchdog”) na obciążonym Studio: `/caveman`, `/memory`, `/todos`, AUTO-09 i „a scope saved as a space”; wszystkie przeszły w ponowieniu dwa razy. Jeden błąd był w nowym teście CMD-64 i jest poprawiony. Dwa zostają na tej gałęzi: „Stop closes a pending AskUserQuestion request…” i „SES-01…” w `serve*.e2e.ts` czekają na dawny formularz pytania; poprawia je `cabf9849` na `ade-parity-wave1`. Żaden wiersz z tego pliku na nich nie polega.
- Ostateczny test CMD-64 uruchomiono pięć razy: cztery razy przeszedł, raz padł tylko przy zamykaniu aplikacji.
- Klient telefonu w przeglądarce (Playwright, `mobile`): 32 z 32.
- Linux: Docker `rust:1` (arm64, `--privileged`, bubblewrap 0.12.0), 30 wybranych testów CLI zaliczonych 2026-12-23 na rewizji 2bb2d1a0; potem zmienił się z nich tylko `statusline_picks_items_takes_a_command_and_resets`, który na nowo przeszedł na macOS. Okna na Linuksie nie uruchamiano.
- Prawdziwy TUI: 2026-12-23, `agent` z rewizji 2bb2d1a0 w prywatnym tmux na tymczasowym HOME.

## Instrukcje projektu: /init

Wiersz: CMD-72
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `serve-commands.e2e.ts` „/init waits for the turn, writes AGENTS.md after approval, and init.md replaces its prompt”; CLI `a_window_starts_init_with_the_users_own_prompt_once_the_turn_ends`.
Wynik: Zaliczone. `/init the orchard` wysłane w trakcie tury stanęło w „Queued messages” i ruszyło po jej końcu. Model dostał prompt o `AGENTS.md` z dopiskiem użytkownika, a plik powstał dopiero po „Allow once”. Po dodaniu `~/.agents/prompts/init.md` i `/reload-skills` kolejne `/init pears` wysłało treść tego pliku z podstawionym argumentem. Co prawdziwy model wpisze do pliku, zależy od niego; tu odpowiedź była gotowa.

## Stan sesji: /status

Wiersz: CMD-73
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `serve-commands.e2e.ts` „/status, /hooks and /sandbox answer during a turn, and the sandbox holds a command in the project”; CLI `a_window_reads_status_and_hooks_and_switches_vim_and_the_sandbox_during_a_turn`.
Wynik: Zaliczone. W trakcie tury okno pokazało wersję, identyfikator otwartej sesji, model, uprawnienia, serwery MCP i kontekst, bez przerywania odpowiedzi. Wiersz konta sprawdza test CLI, bo dom testu okna nie ma konta.

## Mysz terminala: /raw

Wiersz: CMD-74
Data: 2026-12-24
Rewizja: 3a7c5774, Agent CLI 0.1.160
Test: CLI `transcript_select_mode_scrollback_dump_editor_and_raw_mode`; prawdziwy TUI w tmux.
Wynik: Zaliczone. Pierwsze `/raw` wyłączyło w terminalu przechwytywanie myszy (tmux zgłosił wyłączone tryby myszy), drugie je przywróciło. Okno tej komendy nie potrzebuje: zaznaczanie tekstu ma od siebie.

## Klawisze Vim: /vim

Wiersz: CMD-75
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `composer-vim.test.ts`; `serve-commands.e2e.ts` „/vim edits the composer with the CLI's keys, survives a restart and leaves Escape to a running turn”; `agent-defaults.e2e.ts` „CMD-75 and CMD-78: the sandbox and the editing keys are the CLI's own settings”; CLI `vim_mode_toggle_esc_to_normal_and_motions_and_operators`, `a_window_reads_status_and_hooks_and_switches_vim_and_the_sandbox_during_a_turn`.
Wynik: Zaliczone. `/vim` zapisało `editor_mode: vim`, a kompozytor pokazał „-- INSERT --” i „-- NORMAL --”. Działały `0dw`, `u`, `ddp`, `0ea` i wysłanie Enterem z trybu normalnego. Na końcach linii `x`, `X` i `d0` łączą linie tak jak w terminalu, co sprawdza `composer-vim.test.ts`. W trakcie tury pierwszy Escape przeszedł w tryb normalny, a dopiero drugi zatrzymał turę. Po ponownym uruchomieniu aplikacji tryb został; drugie `/vim` zapisało `normal` i wskaźnik zniknął. Ta sama wartość ma pole „Editing keys” w Ustawienia → Chat.

## Pasek statusu: /statusline

Wiersz: CMD-76
Data: 2026-12-24
Rewizja: 3a7c5774, Agent CLI 0.1.160
Test: CLI `statusline_picks_items_takes_a_command_and_resets`; prawdziwy TUI w tmux.
Wynik: Zaliczone. Każdy z pięciu elementów (`cwd`, `git`, `model`, `context`, `cost`) po wyłączeniu znika z rogu terminala i z zapisanej listy, nieznany podaje listę dozwolonych, a `/statusline command` i `reset` zapisują i cofają własne polecenie. W terminalu wynik polecenia pojawił się w rogu. Test znalazł błąd: po ukryciu wszystkich elementów następny start przywracał domyślne; poprawia to `67d747d9`.

## Hooki: /hooks

Wiersz: CMD-77
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `serve-commands.e2e.ts` „/status, /hooks and /sandbox answer during a turn…”; `tool-settings-ui.e2e.ts` „CMD-77 lifecycle hooks of the CLI's files are listed, a project's as skipped until it is trusted”; CLI `a_hook_gets_the_projects_root_even_when_the_session_works_in_a_subfolder` (macOS i Linux).
Wynik: Zaliczone na macOS i, w części CLI, na Linuksie. `/hooks` w oknie wypisało `UserPromptSubmit`, `PreToolUse [Edit]` i regułę `before_tool [WebFetch]` z ich źródłem. Hook sesji uruchomionej w podfolderze `packages` zapisał z `AGENT_PROJECT_DIR` katalog główny projektu; wcześniej dostawał podfolder (`ab65a622`). Ustawienia → Tools → „Lifecycle hooks” pokazały hooki z plików użytkownika i projektu, a hook projektu miał znacznik „Skipped until you trust the project” do czasu zaufania.

## Izolacja poleceń: /sandbox

Wiersz: CMD-78
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `serve-commands.e2e.ts` „/status, /hooks and /sandbox answer during a turn…”; `agent-defaults.e2e.ts` „CMD-75 and CMD-78: …”; CLI `a_sandboxed_command_writes_only_where_its_mode_allows_and_reaches_the_network_only_when_told` (Seatbelt na macOS, bubblewrap na Linuksie), `status_report_shows_mode_and_backend`.
Wynik: Zaliczone na macOS i, w części CLI, na Linuksie, poza `allow_domains`. W trybie `workspace-write` polecenie agenta zapisało plik w projekcie, a zapis poza nim nie powstał. W `read-only` nie powstał też plik w projekcie, a po `/sandbox off` zapis poza projektem przeszedł. Sieć działała tylko po włączeniu `network` (połączenie z lokalnym portem). `/sandbox everything` podało błąd. Ustawienia → Tools zapisały tryb, sieć i `allow_write` do pliku CLI i zostawiły nieznane pola. `allow_domains` nie filtruje niczego: sieć jest otwarta albo zamknięta w całości, co `/sandbox` i opis ustawienia teraz mówią (`836e0cec`). Na Windows CLI nie ma izolacji, więc polecenie przy włączonym trybie zostaje odrzucone: `without_a_backend_an_enabled_sandbox_refuses_the_command` przeszedł w przebiegu 51495962497 (`cli.yml`, `windows-latest`, `a63fd238`).

## Skróty terminala: /keybindings

Wiersz: CMD-79
Data: 2026-12-24
Rewizja: 3a7c5774, Agent CLI 0.1.160
Test: CLI `keybindings_opens_the_file_and_reads_it_back_with_warnings_once_the_editor_closes` (macOS i Linux); prawdziwy TUI w tmux z podstawionym edytorem.
Wynik: Zaliczone na macOS, Linuksie i Windows. `/keybindings` otworzyło `~/.agents/keybindings.json` w edytorze, a po jego zamknięciu plik został wczytany: nowy skrót zadziałał, a nieznana akcja dała ostrzeżenie. Na macOS i Linuksie nie ma ostrzeżenia o skrótach zajętych przez Windows Terminal; ten sam test na Windows wymaga go dla `ctrl+shift+t` i przeszedł w przebiegu 51495962497 (`cli.yml`, `windows-latest`, `a63fd238`).

## Ustawienia terminala: /terminal-setup

Wiersz: CMD-80
Data: 2026-12-24
Rewizja: 3a7c5774, Agent CLI 0.1.160
Test: CLI `terminal_setup_reads_the_attached_terminal_and_writes_only_after_apply`, `detects_known_terminals_from_env`, `vscode_setup_preserves_comments_writes_backup_and_is_idempotent`; prawdziwy TUI w tmux ze zmiennymi każdego terminala. Samych Zed, Alacritty ani VS Code nie uruchamiano.
Wynik: Zaliczone. Z `ALACRITTY_LOG`, `ALACRITTY_SOCKET`, `ZED_TERM` i `VSCODE_IPC_HOOK_CLI` komenda rozpoznała właściwy terminal. Bez `apply` niczego nie zapisała, z `apply` dopisała Shift+Enter, a powtórzona zgłosiła, że ustawienie już jest. Dla Apple Terminal podała, gdzie włączyć Option jako Meta, bo sama tego nie zmienia. Wcześniej czytała zmienne serwera zamiast podłączonego terminala; poprawia to `67d747d9`. Ścieżki pod `APPDATA` sprawdził `windows_keeps_editor_and_alacritty_settings_under_appdata` w przebiegu 51495962497 (`cli.yml`, `windows-latest`, `a63fd238`).

## Subagenci: /agents

Wiersz: CMD-86
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `serve-commands.e2e.ts` „/agents creates and edits a subagent the next turn can start, and skips an untrusted project's”; CLI `a_window_lists_creates_and_edits_subagents_but_only_reads_an_untrusted_projects`.
Wynik: Zaliczone. Lista pokazała subagenta z `.claude/agents` niezaufanego projektu jako pominiętego, bez przycisku edycji. `/agents new reviewer` utworzyło `~/.agents/agents/reviewer.md` i otworzyło go w edytorze okna. W następnej turze subagent ruszył z zapisaną treścią. Po zaufaniu projektowi jego plik dał się edytować, a zapis na plik zmieniony w międzyczasie został odrzucony z „File changed on disk.”.

## Pliki spoza projektu

Wiersz: CMD-88
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `serve-controls.e2e.ts` „CMD-88 files imported from outside the project wait for an answer, given in the terminal or in Settings”; CLI `external_imports_are_asked_about_after_trust_and_the_answer_is_saved`.
Wynik: Zaliczone. Terminal najpierw zapytał o zaufanie, a potem o `shared-rules.md` wczytywany przez `@../shared-rules.md`. Bez odpowiedzi treść pliku nie trafiła do modelu i nic się nie zapisało. Ustawienia → Tools → „Files from outside the project” pokazały plik i „Not answered”. „Import files” zapisało zgodę dla tego projektu, a następna sesja dostała treść pliku i nie zapytała ponownie; „Don't import” ją zabrało. Klawisze `y` i Esc oraz to, że klawisz naciśnięty zaraz po otwarciu nic nie robi, sprawdza test CLI.

## Kalendarz zadań

Wiersz: CMD-91
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138
Test: `automations.e2e.ts` „CMD-91 the next run of a task moves once or is skipped, a past time is refused and the schedule goes on”; `bots.e2e.ts` „the Calendar makes a routine, runs it now, skips, moves and pauses it, in the zone it is shown in”; ADE `a_moved_run_happens_once_and_the_schedule_goes_on`, `a_run_moved_forward_does_not_happen_again_at_its_old_time_and_an_interval_keeps_its_beat`, `a_skipped_run_leaves_a_note_and_does_not_start`, `the_calendar_lists_the_runs_ahead_with_a_moved_one_at_its_new_time`.
Wynik: Zaliczone. „Upcoming runs” pokazało co najmniej siedem najbliższych uruchomień dziennego zadania. Lista ma dziesięć pozycji; gdy jest ich więcej, strona mówi tylko, że w ciągu 7 dni będą kolejne, bez liczby, bo dla częstych zadań silnik podaje najwyżej 60 uruchomień. „Postpone…” z datą z 2020 roku podało „Pick a time in the future.” i niczego nie zmieniło. Przesunięcie o dwie godziny zmieniło tylko najbliższe uruchomienie, a następne zostało o swojej porze. „Skip next” przeszło do kolejnego dnia bez uruchomienia. Samo uruchomienie o przesuniętej porze sprawdzają testy silnika z podstawionym zegarem.

## Praca bez okna i start po zalogowaniu

Wiersz: CMD-92
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138
Test: `background.e2e.ts` „CMD-92 the switches decide what closing the window does, and the login item is the file itself”; `bots.e2e.ts` „bots go on once the window is closed, a second launch brings it back, and login can start it”; ADE `the_login_item_opens_the_app_hidden_whatever_its_path`.
Wynik: Zaliczone na macOS i Windows. Przy włączonym „Keep working after the window closes” zamknięcie okna je ukryło (system zgłosił 0 okien), zaczęta praca bota doszła do końca, a drugie uruchomienie pokazało okno. Przy wyłączonym zamknięcie skończyło aplikację z kodem 0. „Start Agent at login” utworzyło `Library/LaunchAgents/com.rokartur.agent.window.plist` w tymczasowym HOME; usunięty i przywrócony poza aplikacją plik zmienił stan przełącznika, a w ustawieniach aplikacji nic o logowaniu nie ma. Aplikacja uruchomiona z `--background` wykonała zadanie bez okna. Prawdziwego wylogowania i zalogowania nie robiono. Oba testy działają też na `windows-latest` (okno zamyka przycisk paska tytułu, wpis jest wartością `Run` w rejestrze) i nie były tam jeszcze uruchomione. Na Linuksie okna nie sprawdzano.

Windows: test przeszedł 3/3 na Windows Server 2025 w `win-check` 51513725113 (24 grudnia, testy z d7d359ba, aplikacja z a63fd238), razem z próbą „bots go on once the window is closed…”, też 3/3. Tam element logowania to wartość w kluczu `Run` rejestru. W `tauri.yml` 51495962207 (rewizja a63fd238) test wcześniej nie przeszedł, bo liczył pomocnicze okno biblioteki okien. Wypisanie okien procesu pokazało, że główne okno znika po zamknięciu. Teraz liczą się tylko okna z tytułem. Na Linuksie test jest pominięty, bo nie pyta tam systemu o okna.

## Ukryte projekty, liczby linii i zestawy testów okna

Wiersz: CMD-93
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `thread-details.e2e.ts` „CMD-93 a missing folder and one outside Git have no line counts, a repository has them”; `sidebar-sections.e2e.ts` „BAR-09 hidden projects keep their sessions and accept a new one from the palette”; całe `diff-patch.e2e.ts`, `phones-hidden.e2e.ts`, `serve-harness.e2e.ts`, `spaces-and-models.e2e.ts` i `thread-links.e2e.ts`.
Wynik: Zaliczone. Repozytorium pokazało „+2-1”, a folder bez Git i folder, którego nie ma, nie miały liczb ani wiersza zmian. Ukryty projekt zachował sesje i przyjął nową z palety. Pięć zestawów z wiersza przeszło; „a scope saved as a space” dopiero w ponowieniu, bo za pierwszym razem aplikacja nie zamknęła się na czas.
