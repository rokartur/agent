# Glob, LSP, NotebookEdit, Edit, Agent, Goal i limity narzędzi

Wiersze: TOOL-33, TOOL-34, TOOL-35, TOOL-36, TOOL-37, TOOL-38, TOOL-39, TOOL-40, FLG-17
Data: 2026-12-23
Rewizja: gałąź ade-w3-tools na bazie `32d7a042`, kod programu z commitów `81a33963`, `20f74f8d`, `034a6d9d`, `4f11908f`, `59114ead` i `a8d3b90c`. ADE 0.1.138, Agent CLI 0.1.160.

Test: Pliki i nazwy testów są w sekcjach wierszy. Testy okna uruchomiono na podpisanej wersji debug, na Studio (macOS ARM64), poleceniem `bunx playwright test` z `ADE_E2E_PORT=48200`. Testy CLI: `cargo nextest run --locked` w `cli/`.

Wynik: Zaliczone na macOS. CLI: 1416 testów przeszło, 5 pominięto. Okno: `serve-answer`, `serve-events`, `serve-lsp` i `serve-controls` dały 40 zaliczonych testów, 2 pominięte (wymagają narzędzi wideo i PDF) i 1 błąd. Błąd dotyczył testu `/skills`, spoza tych wierszy: aplikacja przekroczyła czas zamykania („teardown watchdog”) przy obciążonym Studio. Uruchomiony osobno przeszedł. Wszystkie testy dziewięciu wierszy przeszły w tym samym przebiegu.

Pliki użyte w próbach (SHA-256):

- `Agent.app/Contents/MacOS/ade-tauri`: `1876dc8e70178e56fdf740882c17c6be563792f281f61398c2e0447613e0d332`
- `cli/target/debug/agent`, macOS: `ec1ecee9b30faedbfec9f707021ff97fea4ca3ae3c42b74be66d6dbe3af1ea62`
- `cli/target/debug/agent`, Linux: `f36fd1cbdadbddb6bbf00fc35994f1a78ee1ad945a56b9735d6b4f5521bd945d`

Po poprawkach z przeglądu (`68382a89`–`d7951468`) powtórzono w oknie TOOL-08 i TOOL-38, oba zaliczone (`ade-tauri` `1e6f9fd8102af3773a3b7148ad917768918b45a48d18b1db9cf9d6ab1e163f20`, `agent` `25db3221dfe53965820cfff44d984985e8d0d72d34d3a799a2793bcd2d41f9c8`), oraz wszystkie testy CLI (zob. `settings-docs-w3.md`).

Symulowany był model: lokalny serwer HTTP z przygotowanymi odpowiedziami. Symulowane były też SearXNG w TOOL-39 i serwer językowy w testach automatycznych TOOL-34. CLI, okno, procesy, pliki, repozytorium Git i katalog domowy na czas próby były prawdziwe. Na Linuksie (Docker `rust:1-trixie`, ARM64) przeszło 27 testów jednostkowych i 6 testów z `cli/tests/acp.rs` dotyczących tych wierszy. Program był sprzed commitu `a8d3b90c`, który zmienia tylko cel. Okna na Linuksie nie uruchomiono. Na Windows nie uruchomiono niczego; `cargo clippy --target x86_64-pc-windows-gnu` przeszedł.

## TOOL-33

Wiersz: TOOL-33
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `cli/src/tools/mod.rs`: `glob_matches_from_its_path_newest_first_and_skips_ignored_folders`
- `ade/web/e2e/serve-events.e2e.ts`: „TOOL-33 TOOL-35 TOOL-36 Glob, replace_all and NotebookEdit show in their cards what they found and changed”

Kroki: Model woła Glob z wzorcem `pears/*.txt` i `path` `orchard`, a potem ze wzorcem bez trafień.

Wynik: Zaliczone. Przed zmianą wzorzec ze znakiem `/` i podanym `path` nie znajdował niczego, bo `rg` dopasowuje takie wzorce do katalogu, w którym działa. Teraz Glob uruchamia `rg` w przeszukiwanym katalogu. Karta pokazuje te same ścieżki, które dostał model. Bez trafień wynik to „No files found.”. Pusty wzorzec i brakujący katalog dają błąd. Pliki są od najnowszego, foldery z `.gitignore` są pominięte, a ścieżki spoza projektu są pełne.

Windows: test okna przeszedł 2/2 w `win-check` 51512420589 (24 grudnia), ze ścieżkami z `\`. W `tauri.yml` 51495962207 (rewizja a63fd238) nie przeszedł na żadnym systemie, bo na maszynach CI brakowało programu `rg`. Testy okna mają go od 6cbcb460.

## TOOL-34

Wiersz: TOOL-34
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `cli/tests/acp.rs`: `lsp_answers_each_operation_from_the_server_of_the_files_language_and_fails_without_one`
- `cli/src/agent/lsp.rs`: `lsp_formatters_render_locations_hover_and_symbols`, `results_show_the_files_own_name_and_keep_other_schemes`, `windows_uris_put_the_drive_in_the_path` (tylko Windows)
- `ade/web/e2e/serve-lsp.e2e.ts`: „TOOL-34: LSP queries show the server's answers and a file without a server is an error”
- Próba z prawdziwym serwerem: `agent -p` i Apple clangd 21.0.0, projekt C i C++ w katalogu ze spacją w nazwie. Wykonano ją na wcześniejszej wersji CLI z tym samym kodem LSP (`c198acfd5815c7926ccc05760292879c56a464a90a0223c92324939e1040a418`).

Kroki: Model zadaje wszystkie sześć operacji: `goToDefinition`, `goToImplementation`, `findReferences`, `hover`, `documentSymbol` i `workspaceSymbol`. Potem pyta o plik z rozszerzeniem bez serwera.

Wynik: Zaliczone.

- clangd: definicja `pear.c:2:5`, odwołania w wierszach 2 i 4, opis funkcji z komentarzem, symbole obu plików, implementacja metody wirtualnej `src/fruit.cpp:3:9` i wyszukane symbole `weigh`.
- Brak serwera: „No LSP server configured for .txt files.” z oznaczeniem błędu. Karta w oknie jest czerwona. Niezainstalowany serwer daje osobny komunikat „… is not installed …”, a kolejne pytanie „… is disabled for this session.”.
- Naprawiono ścieżki w odpowiedziach. Plik ze spacją lub polską literą miał w wyniku `%20` albo `%C5%82`, więc model nie mógł go otworzyć.
- rust-analyzer nie był zainstalowany w toolchainie na Studio. Agent odpowiedział wtedy błędem „[lsp] rust-analyzer stopped …”.

Windows: `windows_uris_put_the_drive_in_the_path` przeszedł w `cli.yml` 51495962497 (rewizja a63fd238). Sprawdza zamianę adresu `file:///c%3A/…` na ścieżkę Windows. Test okna pomija Windows, a w `cli.yml` obejmują ją dwa testy CLI z listy.

## TOOL-35

Wiersz: TOOL-35
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `cli/src/tools/notebook.rs`: `notebook_edit_replaces_inserts_and_deletes_cells`
- `cli/src/agent/permissions.rs`: `a_notebook_request_names_the_cell_and_shows_its_new_source`
- `cli/src/acp.rs`: `an_edit_shows_where_it_is_and_its_diff`
- `ade/web/e2e/serve-events.e2e.ts`: test z TOOL-33

Kroki: Model podmienia komórkę po `cell_id`, wstawia komórkę markdown pod `cell_number` 0 i usuwa komórkę po `cell_id`. Osoba zatwierdza każdą zmianę.

Wynik: Zaliczone. Test CLI obejmuje oba typy komórek, trzy tryby, zmianę typu komórki i błędy: brak komórki, numer poza zakresem, nieznane id i brak `new_source`. Błąd nie zmienia pliku.

Dodano w oknie i CLI:

- Pytanie o zgodę mówi, którą komórkę i jak zmieni, i pokazuje jej nową treść. Wcześniej pokazywało tylko ścieżkę pliku.
- Wywołanie ma kartę edycji z treścią komórki, a okno oznacza zapisane wiersze jako pracę agenta. Wcześniej miało zwykłą kartę narzędzia.
- Plik zachowuje swoje wcięcie. Wcześniej każda zmiana przepisywała cały notatnik z wcięciem dwóch spacji.

## TOOL-36

Wiersz: TOOL-36
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `cli/src/tools/hashline.rs`: `replace_match_refuses_a_fragment_that_occurs_twice`, `replace_match_applies_all_edits_or_none`
- `ade/web/e2e/serve-events.e2e.ts`: test z TOOL-33

Kroki: Plik ma trzy razy słowo `pear`. Model woła Edit bez `replace_all`, potem z nim, potem z listą `edits`, w której jeden element ma `replace_all`.

Wynik: Zaliczone. Bez `replace_all` wynik to błąd `[E_AMBIGUOUS] old_string occurs 3…` z podpowiedzią `set replace_all: true`, a plik się nie zmienił. Z nim zmieniły się wszystkie trzy wystąpienia. W `edits[]` pole działa osobno dla każdego elementu.

## TOOL-37

Wiersz: TOOL-37
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `cli/tests/acp.rs`: `an_agent_of_a_named_type_gets_the_prompt_model_and_tools_of_its_markdown_file`
- `cli/src/agent/agents.rs`: `loads_claude_and_agents_definitions_with_crlf_and_trust_rules`
- `ade/web/e2e/serve-events.e2e.ts`: „TOOL-37 a named agent type takes the prompt and tools of its Markdown file”

Kroki: Plik `.agents/agents/counter.md` podaje instrukcję, narzędzia `Read, Grep` i model. Model uruchamia taki typ przez `subagent_type` i przez `tasks[].subagent_type`, a potem podaje nieznany typ.

Wynik: Zaliczone. Oba subagenty dostały instrukcję z pliku, wskazany model i tylko dwa narzędzia. Zadanie bez typu dostało model i narzędzia sesji. Karty pokazują typ i odpowiedź, a `/tasks` oba subagenty. Nieznany typ i plik z niezaufanego projektu dają błąd „Unknown subagent_type …”.

## TOOL-38

Wiersz: TOOL-38
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `cli/src/tools/goal.rs`: `completion_requires_evidence_and_preserves_decision_source_across_resume`, `continues_until_paused_by_esc_or_budget`
- `cli/src/tui/tests/app.rs`: `enter_on_goal_shows_a_finished_goal_and_pause_leaves_it_finished`
- `cli/src/tui/controls/privacy.rs`: `prose_may_name_a_credential_but_not_show_one`
- `ade/web/e2e/serve-answer.e2e.ts`: „TOOL-08: setting a continuing goal needs a choice and completion records evidence” i „TOOL-38: a goal the agent reports impossible stops with its reason and stays stopped after a restart”

Kroki: Osoba ustawia cel przez `/goal`. Model zgłasza go jako niemożliwy bez uzasadnienia, a potem z uzasadnieniem „No deploy credentials on this computer.”. Test zamyka okno i serwer sesji, otwiera je ponownie i zadaje następne pytanie.

Wynik: Zaliczone. `complete` i `impossible` bez `evidence` są odrzucone, a cel zostaje aktywny. Po uzasadnieniu cel się kończy i agent nie dostaje kolejnych poleceń. `/goal` w oknie i w terminalu pokazuje stan, kto zdecydował i uzasadnienie, także po ponownym uruchomieniu. `cli/docs/run-modes.md` opisuje to samo.

Naprawiono w oknie:

- Wiersz stanu nad polem tekstowym nie pokazywał celu niemożliwego. Teraz pokazuje „Goal impossible”.
- Cel, który agent ustawił sam, pojawiał się dopiero po ponownym otwarciu sesji.
- `/goal` zamieniał na `[secret]` każdy wiersz ze słowem takim jak „credentials” lub „token”. Znikało przez to najczęstsze uzasadnienie. Teraz ukryty jest wiersz z wartością, którą rozpoznaje `sensitive` (`cli/src/tui/controls/privacy.rs`): znany prefiks klucza, `klucz=wartość` albo po słowie takim jak „password” wartość od 8 znaków, która nie składa się z samych liter. Zdanie „The password is hunter2222” pozostaje widoczne. Rozmowa pokazuje ten sam tekst.

Naprawiono w terminalu i oknie:

- Enter na `/goal` w terminalu otwierał listę argumentów z zaznaczonym `pause`, a drugi Enter wstrzymywał cel. Teraz Enter pokazuje stan celu.
- `/goal pause` zamieniał cel zakończony lub niemożliwy na wstrzymany. Teraz odpowiada, że cel jest już zakończony, a okno nie proponuje `pause`.
- Wznowiony cel zachowywał stare uzasadnienie, a `/goal done` podawał powód niemożliwości jako dowód wykonania. Teraz oba je usuwają.

## TOOL-39

Wiersz: TOOL-39
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `cli/src/agent/search.rs`: `parallel_workers_share_exactly_two_hundred_calls`, `refill_preserves_fractions_and_never_exceeds_capacity`
- `cli/tests/acp.rs`: `a_background_script_spends_the_web_searches_of_its_session`, `web_search_has_eight_uses_per_call_and_a_shared_turn_limit`
- `ade/web/e2e/serve-events.e2e.ts`: „TOOL-39 the session and its workflow agents share one search limit that comes back by the hour”

Kroki: Limit to 2 wyszukiwania i 1 na godzinę. Szuka sesja, potem agent workflow, potem znowu sesja. Test cofa o godzinę czas ostatniego wyszukiwania w `~/.agents/search-usage/` i szuka dwa razy.

Wynik: Zaliczone. Trzecie wyszukiwanie dało „WebSearch limit reached (2 calls, +1/hour). No search ran. …” w karcie i u modelu, a do SearXNG nie poszło zapytanie. Po godzinie przeszło dokładnie jedno. Upływ godziny był symulowany zmianą zapisu.

`/usage` w oknie nie pokazywał pozostałych wyszukiwań, choć opisuje to `cli/docs/tools.md`. Dodano wiersz `WebSearch · 0/2 left · +1/h`.

Limit obejmuje sesję, agentów workflow i skrypty Code w tle. Zwykły subagent narzędzia Agent nie ma narzędzi WWW. Limit odnawia się stopniowo. W trybach `-p`, `--json`, `--headless` i ACP każde polecenie zaczyna z pełnym limitem.

## TOOL-40

Wiersz: TOOL-40
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- `cli/src/tools/guard.rs`: `refuses_catastrophic_deletes_on_unix_and_windows`
- `cli/tests/acp.rs`: `deleting_the_home_or_the_root_is_refused_until_the_environment_allows_it`
- `ade/web/e2e/serve-events.e2e.ts`: „TOOL-40 deleting the home folder or the root is refused without asking” i „… asks with AGENT_ALLOW_DANGEROUS_RM”

Kroki: Model woła Bash z `rmdir ~` i `rmdir /`. `rmdir` przechodzi przez tę samą blokadę co `rm`, a nie usunie katalogu z zawartością, więc próba jest bezpieczna. Katalog domowy był tymczasowy.

Wynik: Zaliczone. Bez zmiennej wynik to „Refused: deleting … would remove the disk root, home folder, or a top-level system folder.”, bez pytania o zgodę, także w trybie pełnego dostępu. Z `AGENT_ALLOW_DANGEROUS_RM=1` okno pyta o zgodę, a polecenie się uruchamia.

Wiersz mówi też o katalogu projektu. Program go nie chroni: `is_protected_path` w `cli/src/tools/guard.rs` nie zna katalogu projektu, a `cli/docs/tools.md` wymienia tylko korzeń, katalog domowy i główne foldery systemowe. Zwykłe pytanie o zgodę w trybie `ask` nadal obowiązuje. Potrzebna jest poprawka treści wiersza.

## FLG-17

Wiersz: FLG-17
Data: 2026-12-23
Rewizja: jak wyżej

Test: `cli/tests/acp.rs`: `headless_prints_the_output_of_a_running_command_as_progress_of_its_call`

Kroki: `agent --headless` uruchamia Bash `echo pear; sleep 2; echo plum`, a potem Read.

Wynik: Zaliczone. Pierwsze zdarzenie to `{"type":"progress","id":"toolu_run","text":"pear"}` i przychodzi, zanim polecenie się skończy. Każde zdarzenie `progress` ma tylko pola `type`, `id` i `text`, a `id` wskazuje działające wywołanie. Tabela trybów w `cli/docs/run-modes.md` nie wymieniała zdarzeń `progress` i `message`. Dodano je.
