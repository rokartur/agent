# Aliasy i komendy CLI w oknie

Wspólne dla wszystkich sekcji: ADE 0.1.138 i Agent CLI 0.1.160 zbudowane z tej samej rewizji na Studio (macOS ARM64). SHA-256 `Agent.app/Contents/MacOS/ade-tauri` `c59f723bee868a11d743b77ba3619c8bbc1dff359ed7aa33dc06fa4a391533ba`, `cli/target/debug/agent` `81bd1500e345a7415efec41c0e5556852056764261dfae5b8f57dccc037ae632`. Testy okna uruchamiają spakowaną Agent.app i prawdziwe `agent serve` na tymczasowym HOME, a obok drugiego klienta tej samej sesji: terminal. Atrapą jest tylko model: lokalny serwer HTTP z gotowymi odpowiedziami, także recenzenta trybu auto i streszczenia. Żaden test nie użył konta ani sieci. Linuksa i Windows nie sprawdzano w tym przebiegu.

Przebiegi:

- CLI: `cargo nextest run --locked` 1418 zaliczonych, 5 pominiętych; `cargo fmt --check` i `cargo clippy --all-targets --locked -- -D warnings` czyste. W pierwszym przebiegu padł raz niezwiązany `spinner::tests::a_closed_step_shows_its_mark_its_note_and_its_time`, zależny od czasu; w następnym przeszedł.
- ADE: `cargo nextest run --workspace --locked` 2661 zaliczonych, 10 pominiętych; clippy czysty. `ade/web`: vitest 3080 zaliczonych, 2 pominięte; tsc, oxlint i oxfmt czyste.
- Playwright na spakowanej aplikacji, pierwszy przebieg: 241 zaliczonych (z jednorazową próbą streszczenia trwającego 75 s), 8 niezaliczonych. Pięć z nich padło tylko przy zamykaniu aplikacji („teardown watchdog”) na obciążonym Studio: `/caveman`, `/memory`, `/todos`, AUTO-09 i „a scope saved as a space”; wszystkie przeszły w ponowieniu dwa razy. Jeden błąd był w nowym teście CMD-64 i jest poprawiony. Dwa zostają na tej gałęzi: „Stop closes a pending AskUserQuestion request…” i „SES-01…” w `serve*.e2e.ts` czekają na dawny formularz pytania; poprawia je `cabf9849` na `ade-parity-wave1`. Żaden wiersz z tego pliku na nich nie polega.
- Ostateczny test CMD-64 uruchomiono pięć razy: cztery razy przeszedł, raz padł tylko przy zamykaniu aplikacji.
- Klient telefonu w przeglądarce (Playwright, `mobile`): 32 z 32.

## Nowa rozmowa: /new

Wiersz: CMD-62
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `serve-picker.e2e.ts` „/new waits for the current turn, resets defaults and keeps old messages above a local boundary” (ten sam przebieg co `/clear`); CLI `only_commands_that_change_the_conversation_wait_for_the_turn` i `claude_and_codex_command_names_reach_the_same_commands`; `prompt-routing.test.ts` porównuje listę aliasów okna z `BUILTIN_COMMANDS`.
Wynik: Zaliczone. `/new` wysłane w trakcie tury nie zrobiło nic do jej końca, potem pojawiło się „Your next message starts a fresh session”. Następna wiadomość otworzyła nową sesję CLI z domyślnym modelem i wysiłkiem, a do modelu nie trafił żaden tekst poprzedniej rozmowy. Plik starej sesji nie zmienił się i `/resume` do niej wraca. W terminalu `/new` czeka w kolejce komend i wykonuje to samo polecenie co `/clear`.

## Aliasy /rename, /add-dir, /approvals, /cost, /diff i /ps

Wiersze: CMD-63, CMD-66, CMD-69, CMD-81, CMD-84, CMD-85
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `serve-commands.e2e.ts` „CMD-63 CMD-66 CMD-69 CMD-81 CMD-84 CMD-85: an alias is offered and runs the command it stands for, in the window and the terminal”; CLI `claude_and_codex_command_names_reach_the_same_commands`; pełne zachowanie komend docelowych: `serve-review.e2e.ts` (`/git`), `serve-panels.e2e.ts` (`/tasks`), `serve-commands.e2e.ts` (`/workspace`), `serve-preferences.e2e.ts` (`/usage`).
Wynik: Zaliczone. Menu `/` kompozytora podpowiada każdy alias. `/rename July ledger` zmienił tytuł także w terminalu, a samo `/rename` podało „Usage: /rename-title <name>”. `/add-dir ../shared notes` dodał katalog ze spacją w nazwie, a terminal potem zgłosił, że jest już dodany. `/approvals` pokazało tryb, `/approvals accept edits` go zmieniło. `/cost` otworzyło zużycie sesji (110 tokenów), `/ps` zadania, a `/diff` panel Git z nieśledzonym plikiem `untracked.txt`. Te same aliasy zadziałały w terminalu tej samej sesji. Żaden nie trafił do historii rozmowy ani do modelu.

## Cofnięcie rozmowy: /rewind

Wiersz: CMD-64
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `serve-commands.e2e.ts` „CMD-64: /rewind waits for the turn, then restores only the files or replaces the tail with a summary”; `serve.e2e.ts` „SES-10: …” i test z „Revert files too” (kod z rozmową oraz sama rozmowa); CLI `the_rewind_panel_asks_what_to_restore_and_restores_the_draft_only_with_the_conversation`, `a_window_restores_only_the_code_or_replaces_the_tail_with_a_summary`, `a_rewind_validates_its_target_and_replays_before_returning_the_private_draft`, `a_tail_replaced_by_a_summary_survives_a_quit_and_a_refused_prompt`, `only_commands_that_change_the_conversation_wait_for_the_turn`; ADE `a_control_times_out_unless_it_waits_for_the_model_and_a_lost_connection_ends_both`, `a_rewind_reads_the_request_of_an_earlier_page_and_never_guesses`; `mobile-ipc.test.ts` „CMD-64: rewinds an earlier computer the way it reads…”.
Wynik: Zaliczone. `/rewind` wysłane w trakcie tury stanęło w „Queued messages”, a lista promptów otworzyła się po jej końcu, od najnowszego. „Revert only files” usunęło plik utworzony przez agenta, zostawiło plik zmieniony potem przez użytkownika („Kept edited.txt: changed after the agent wrote them.”) i całą rozmowę. „Summarize from here” zastąpiło wybrany prompt i dalszy ciąg streszczeniem; następne zapytanie do modelu zawierało początek rozmowy i streszczenie, bez usuniętego promptu. „Revert files too” i „Revert and keep changes” cofnęły rozmowę i oddały prompt do kompozytora, pierwsze razem z plikami. Panel terminala pokazał te same cztery zakresy, a Esc wraca w nim do listy promptów. Gdy streszczenie się nie udało, rozmowa została.

Streszczenie pisze model, więc może trwać. Z kodu wynikało, że okno po 60 s zgłosi błąd, a CLI będzie pracować dalej i potem zmieni rozmowę. Teraz okno czeka na wynik, a „Cancel” kończy żądanie: okno pokazało „Operation aborted”, a wiadomości w pliku sesji zostały te same. Zatrzymanie wcześniejszej tury nie przerywa streszczenia. Jednorazowa próba z modelem, który odpowiadał 75 s, zamknęła okno dialogu bez błędu po 74,7 s; tego testu nie ma w repozytorium, bo trwałby ponad minutę w każdym przebiegu CI.

Streszczenie trafia do pliku sesji w tym samym wpisie `rewind`, który usuwa wiadomości. Po `/reload`, czyli w nowym procesie CLI, następna wiadomość zaniosła je do modelu. Zostaje też po prompcie odrzuconym przez dostawcę. Telefon ze stroną wczytaną przed aktualizacją komputera cofa dalej: serwer przyjmuje dawne pole `files`. Prawdziwego telefonu nie użyto.

## Kopia rozmowy: /branch

Wiersz: CMD-65
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `serve-panels.e2e.ts` „/branch opens a different session and Go back returns to the untouched source (1100px)” (ten sam przebieg co `/clone`); CLI `claude_and_codex_command_names_reach_the_same_commands`, `only_commands_that_change_the_conversation_wait_for_the_turn`.
Wynik: Zaliczone. `/branch` pyta o potwierdzenie, otwiera kopię w osobnej sesji i pliku, a dalszy ciąg w kopii nie zmienił pliku oryginału. Po „Go back” oryginał odpowiada bez tekstu z kopii. `/branch` wysłane w trakcie tury stanęło w kolejce i zapytało o potwierdzenie dopiero po jej końcu.

## Katalog roboczy: /cd

Wiersz: CMD-67
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `serve-commands.e2e.ts` „CMD-67: /cd waits for the turn, moves the session outside its repository and keeps the conversation”; CLI `a_window_reads_the_place_and_the_release_and_moves_only_to_a_folder`.
Wynik: Zaliczone. `/cd` bez ścieżki, ze ścieżką nieistniejącą i ze ścieżką pliku podało po jednym konkretnym błędzie i nie przeniosło sesji. `/cd ../other place` w trakcie tury czekało w kolejce, potem przeniosło sesję poza repozytorium. Ta sama sesja i rozmowa zostały, zapis sesji w ADE wskazał nowy katalog, a następne zapytanie do modelu miało pierwszą wiadomość i notę o przeniesieniu. `/cd` z terminala przeniosło sesję z powrotem, co okno pokazało.

## Miejsce, wersja i statystyki: /pwd, /release-notes i /stats

Wiersze: CMD-68, CMD-82, CMD-83
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `serve-commands.e2e.ts` „CMD-68 CMD-82 CMD-83: /pwd, /release-notes and /stats answer during a turn”; CLI `a_window_reads_the_place_and_the_release_and_moves_only_to_a_folder`, `claude_and_codex_command_names_reach_the_same_commands`, `settings_stats_switches_models_ranges_and_scrolls_to_the_last_row`.
Wynik: Zaliczone. W trakcie tury `/pwd` pokazało katalog sesji, a `/release-notes` wersję zgodną z `agent --version` i klikalny odnośnik do `releases/tag/v<wersja>`; odnośnika nie otwierano. `/stats` otworzyło stronę Usage: „1 session”, sumę tokenów i wykres tokenów w czasie policzone z dziennika tej sesji, a „Back to the session” wróciło do rozmowy. W terminalu `/stats` otwiera kartę Stats z liczbą sesji i wykresem „Tokens per day” dla 30 i 7 dni.

## Uprawnienia i odmowy recenzenta: /permissions i /auto-review

Wiersze: CMD-70, CMD-71
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `serve-commands.e2e.ts` „CMD-70 CMD-71: /auto-review allows a denied call once by number or for the session, and /permissions takes it back”; `agent-defaults.e2e.ts` „SET-09, SET-10 and SET-11: permission defaults, reviewer and rule edits preserve other groups” (reguły w Ustawieniach); CLI `permissions_lists_rules_by_source_and_edits_only_global_ones_and_session_grants`, `a_denied_call_is_granted_once_or_for_the_session_and_only_that_call`, `a_window_allows_a_denied_call_by_number_or_choice_and_removes_a_session_approval`.
Wynik: Zaliczone. Recenzent odmówił dwóch zapisów. `/auto-review 1` pozwoliło najnowszemu dokładnie raz: drugi raz recenzent znów go odrzucił. „Allow for this session” pozwoliło drugiemu dwa razy z rzędu, a „Remove session approval” w `/permissions` przywróciło odmowę. Numer spoza listy podał sposób użycia, a treść odmówionego wywołania nie trafiła do prośby użytkownika. W Ustawieniach dodano i usunięto po jednej regule „allow”, „ask” i „deny”, a wcześniejsze reguły zostały; błędna reguła podała oczekiwany kształt `Tool(pattern)`. W panelu terminala sprawdzono Tab, Shift+Tab, strzałki, Enter, Esc, A i D: zmianę trybu, dodanie i usunięcie reguły odmowy oraz usunięcie zgody sesji. Ctrl+X O zezwala na najnowszą odmowę raz, Ctrl+X Y do końca sesji.

## Szybkość wprost: /fast on i /fast off

Wiersz: CMD-87
Data: 2026-12-24
Rewizja: 3a7c5774, ADE 0.1.138, Agent CLI 0.1.160
Test: `serve-speed.e2e.ts` i `serve-preferences.e2e.ts` „CMD-17: …”; CLI `fast_and_config_arguments_set_the_value_they_name`.
Wynik: Zaliczone. `/fast on` ustawia „fast”, a `/fast off` „standard” niezależnie od poprzedniej wartości, także powtórzone. Model z poziomami Responses dostał wtedy `service_tier` `priority` i `standard`, a przycisk szybkości pokazał tę wartość. Model bez tej funkcji nie ma przycisku szybkości i nie dostał pola `service_tier` ani `speed`. `/fast maybe` podało listę wartości i nic nie zmieniło.
