# Klawisze i wklejanie w kompozytorze (fala 3)

Wspólne dla sekcji niżej:

- Okno: `Agent.app`, wersja 0.1.138, debug, podpis ad hoc, macOS ARM64. SHA-256 `Contents/MacOS/ade-tauri`: `cfc2c930ba463618cbff297f939298da15ab195d08e59bee0ba4900544bc5b60`. E2E: `ADE_APP=…/ade-tauri bunx playwright test`, osobny HOME dla każdego testu.
- CLI: `agent` 0.1.160 z tej gałęzi, SHA-256 `fdd661d7341eb3e37762f3337fefef9bcd62f93254183af8b42539fa5496e1bf`. Terminal: prawdziwe `agent` w tmux (`-L ade-w3-composer`), pusty HOME, `TERM=xterm-256color`.
- Podstawione: dostawca modelu (lokalny serwer HTTP ze skryptem odpowiedzi), `gh` i edytor (skrypty na `PATH`), w testach `thread.e2e.ts` także agent ACP. Zdarzenie wklejenia w oknie wysyła test, z własnym `DataTransfer`. Schowka systemu nie użyto.
- Nie sprawdzono w tym przebiegu: Windows i Linux. Testy e2e z tego pliku uruchamia tam `tauri.yml`, testy CLI `cli.yml`.

Przebiegi na Studio, 2026-12-24, po poprawkach z przeglądu:

- E2E, jeden proces: całe pliki `thread`, `serve-follow-ups`, `serve-model-keys`, `serve-history`, `serve-pr-mentions` i `composer-files`, 84 z 84.
- E2E „KEY-43…” i „KEY-31…” z `serve-follow-ups`, już z testem czekającego `/context`: 6 z 6. Potem pliki pytań, zgód i paneli z `panel-keys-w3.md`: 143 z 143.
- Pierwszy przebieg po poprawkach, przy obciążeniu Studia około 50: 28 z 35. Siedem testów wykonało wszystkie kroki, ale aplikacja przekroczyła czas zamykania (`Teardown watchdog expired`). Wszystkie przeszły w następnym. Ten sam błąd miało 2026-12-23 16 z 81 uruchomień przy trzech aplikacjach naraz. Opisuje go już `handoff-window.md`, przyczyny nie ustalono.
- „ArrowUp reads an older page…” zawiódł raz 2026-12-23: po 5 s okno pokazywało odpowiedź 50 z 51. We wszystkich późniejszych uruchomieniach przeszedł. Przyczyny nie ustalono.
- Terminal: skrypt w tmux przeszedł w całości w jednym przebiegu.
- CLI: `cargo fmt --check`, clippy i `cargo test --locked` bez błędów (1423 testy, 5 pominiętych na stałe). Przy domyślnym limicie 256 otwartych plików testy padały na „Too many open files”, więc użyto `ulimit -n 8192`. Wcześniejszy przebieg zawisł, bo dwa testy w `serve.rs` dzieliły jeden katalog. Mają teraz osobne. Dziewięć testów `acp.rs` w tym samym przebiegu nie dostało w 30 s odpowiedzi od świeżo zbudowanego programu. W następnym przeszły.
- Okno: Vitest 3057 testów, lint, format i typy bez błędów. `cargo test -p ade-tauri` (1818 testów), clippy i fmt przeszły 2026-12-23. Poprawki z przeglądu nie zmieniły w `ade/` kodu Rust.

## Pull requesty i treść umiejętności

Wiersze: DYN-13, DYN-14
Data: 2026-12-24
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: `#` proponuje pull requesty, a `:` umiejętności, w terminalu i w oknie.
Test: `serve-pr-mentions.e2e.ts` „CHAT-28: # ranks linked PRs…” i „CHAT-28: # explains why…”, `thread.e2e.ts` „CHAT-23 and CHAT-24…”; CLI `dollar_colon_and_hash_open_skill_snippet_and_pull_request_menus_with_a_dim_tail`; przebieg w tmux.

- DYN-13, terminal: `Check #` pokazało „Sort pears” i „Pack plums” z podstawionego `gh`, `#pea` zostawiło pierwszy, a Tab wpisał `#12` ze znacznikiem wklejki. Model dostał tytuł, treść i diff. `@pea` nie pokazało żadnego pull requesta: `@` szuka plików.
- DYN-13, okno: `#` stawia powiązane pull requesty na górze, szuka po numerze i tytule, a wybór dołącza dokument z tytułem, treścią i diffem. Repozytorium bez zdalnego hosta dostaje wyjaśnienie i pustą listę.
- DYN-13, terminal bez `gh` na `PATH` i z `gh`, które kończy się błędem: `#` nic nie proponuje, `Check #12` zostaje w szkicu, komunikatu nie ma.
- DYN-14, terminal: `Next :harv` pokazało umiejętność, a Tab zamienił to na jej treść bez nagłówka YAML.
- DYN-14, okno: to samo dla pliku z CRLF. Ukryta umiejętność nie jest proponowana. Ucięty plik daje komunikat i zostawia szkic. W sesji, której pliki leżą na innym komputerze, okno nie rozwija treści i `:` nic nie proponuje.

## Długie wklejki

Wiersz: DYN-15
Data: 2026-12-24
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Wklejka powyżej 3 linii jest jednym znacznikiem w terminalu i w oknie. Okno dostało to w tej fali.
Test: `thread.e2e.ts` „DYN-15: a long paste is one tag…”, `composer-pastes.test.ts`, `composer-line-keys.test.ts` „DYN-15…”; CLI `a_long_paste_shows_as_a_tag_that_take_expands`, `a_word_key_takes_a_paste_tag_whole_and_the_kill_ring_outlives_the_tag`, `the_same_paste_again_at_its_tag_expands_it_in_one_undo_step`, `a_paste_tag_previews_its_text_and_a_double_click_expands_it`; przebieg w tmux.

- Okno: 12 linii dało `[Pasted text #1 +12 lines]`, a ramka nad polem 6 pierwszych linii i „… 6 more lines”. Odejście kursora chowa ramkę. Przy wysokości okna 440 px ramki nie ma, a znacznik zostaje.
- Okno: ta sama wklejka przy znaczniku i dwuklik wstawiają całość, a jedno cofnięcie przywraca znacznik. Backspace usuwa cały znacznik, cofnięcie go oddaje. Zapisany szkic i wysłana wiadomość mają pełny tekst.
- Terminal: ten sam znacznik i ramka przy 40 wierszach. Przy 7 wierszach ramka pokazała jedną linię i „… 11 more lines”, przy 3 wierszach jej nie było: ma tyle linii, ile czwarta część wysokości, najwyżej 6. Druga taka sama wklejka rozwinęła tekst, a `Ctrl+_` go zwinęło. Dwuklik sprawdza test jednostkowy.
- Błąd usunięty po przeglądzie: Option+Backspace, Ctrl+W, Option+D i Ctrl+Delete ucinały znacznik w połowie, więc z wiadomości znikał wklejony tekst. Teraz w oknie i w terminalu usuwają cały znacznik, a Ctrl+Y go oddaje. Zaznaczenie, które kończy się w środku znacznika, okno rozszerza do całego.
- Kopiowanie i wycięcie w oknie oddają tekst, nie znacznik. Zdarzenia wysłał test, bez schowka systemu.
- Kill ring trzyma pełny tekst: po wysłaniu wiadomości Ctrl+Y oddał 12 linii, a nie znacznik, który już nic nie znaczy.

## Polecenie w tle

Wiersz: KEY-31
Data: 2026-12-24
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Ctrl+B przenosi działające polecenie do tła w terminalu i w polu wiadomości okna. Bez działającego polecenia ani subagenta mówi o tym i nic nie zmienia.
Test: `serve-follow-ups.e2e.ts` oba testy „KEY-31…”, `hotkeys.test.ts` „KEY-31…”; CLI `ctrl_b_asks_for_the_background_only_while_a_command_or_subagent_runs`, `ctrl_b_leaves_the_runs_going_and_their_answers_arrive_as_follow_ups`, `ctrl_b_as_a_call_ended_does_not_send_the_next_command_to_the_background`, `a_window_sends_everything_waiting_now_and_moves_only_a_running_job_to_the_background`; przebieg w tmux.

- W obu miejscach polecenie czekało na plik. Po Ctrl+B model odpowiedział od razu, a po utworzeniu pliku dostał wynik „pears counted”. Szkic został w polu.
- Subagent, w oknie i w terminalu: jego model trzymał odpowiedź. Po Ctrl+B sesja dostała „Moved sa-1 (Pear count) to the background” i odpowiedziała od razu, a wynik subagenta przyszedł później jako wiadomość.
- Błąd usunięty przy okazji: Ctrl+B bez działającego polecenia zostawiało prośbę, która wysyłała do tła następne polecenie. Tak samo działało naciśnięcie w chwili, gdy kończył się subagent. Teraz prośbę kasuje początek następnego wywołania.
- Polecenia `!cmd` użytkownika nie da się przenieść, bo nie ma terminala w tle. Ctrl+B mówi teraz, że nic nie działa, zamiast obiecywać przeniesienie.
- W trakcie tury sesji `agent` Ctrl+B w polu wiadomości ma pierwszeństwo przed przełącznikiem paska bocznego. Poza turą przełącza pasek.

## Zewnętrzny edytor

Wiersz: KEY-32
Data: 2026-12-23
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Ctrl+G i Ctrl+X Ctrl+E otwierają prompt w `$VISUAL`, a bez niego w `$EDITOR`. Bez żadnego edytora jest komunikat, a szkic zostaje.
Test: przebieg w tmux; CLI `without_visual_and_editor_the_first_installed_one_opens_and_none_is_an_error`, `split_editor_command_handles_args_and_quoted_paths`, `ctrl_s_stashes_and_restores_draft_with_pastes_and_images_and_ctrl_g_requests_editor`.

- Podstawiony edytor dopisał tekst, który wrócił do pola. Link `file://` z transkryptu otworzył się w `$VISUAL` (`wire:open_file`).
- Bez `VISUAL` i `EDITOR` oraz bez `code`, `nano` i `vi` na `PATH`: „No editor found. Set VISUAL or EDITOR (for example `code --wait` or `nano`).”. Wcześniej ten komunikat był na Uniksie nieosiągalny, bo CLI zawsze próbowało uruchomić `vi`.

## Historia, schowek szkicu, kill ring i cofanie

Wiersze: KEY-33, KEY-34, KEY-35, KEY-36, KEY-42
Data: 2026-12-24
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Klawisze działają w polu wiadomości okna tak jak w terminalu.
Test: `thread.e2e.ts` „KEY-33 KEY-34 KEY-35 KEY-36 KEY-42…”, `composer-line-keys.test.ts`, `composer-history.test.ts`, `composer-send.test.ts`; CLI `history_walks_back_and_forth_from_an_empty_editor`, `ctrl_s_stashes_and_restores_draft_with_pastes_and_images_and_ctrl_g_requests_editor`, `readline_kill_ring_yank_alt_d_and_ctrl_underscore_undo`, `ctrl_alt_letters_run_no_shortcut_because_windows_reports_altgr_so`, `alt_gr_types_polish_letters_on_windows`; przebieg w tmux.

- KEY-33: Ctrl+P przeszło wstecz przez dwa prompty wątku, Ctrl+N z powrotem do pustego pola. W szkicu z dwiema liniami przesuwają kursor między liniami. Na Windows i Linuksie te klawisze ma domyślnie okno (szukanie pliku, nowa sesja); test usuwa te skróty w `keybindings.json`.
- KEY-34: Ctrl+S opróżniło pole i pokazało znacznik odłożonego szkicu, drugie Ctrl+S oddało szkic.
- KEY-35: Ctrl+W, potem Ctrl+Y oddało słowo, a Option+Y zamieniło je na usunięte wcześniej.
- KEY-36: Option+D, Option+Delete i Ctrl+Delete usunęły następne słowo i zatrzymały się na końcu linii.
- KEY-42: Ctrl+Shift+- cofnęło kolejno zmiany z kill ringu. Terminal bez protokołu Kitty wysyła Ctrl+_ jako 0x1F, a Ctrl+] jako 0x1D, które crossterm czyta jako Ctrl+7 i Ctrl+5. CLI ich nie rozpoznawało; teraz Ctrl+_ cofa, a Ctrl+] otwiera link w trybie transkryptu. Oba sprawdzono w tmux, który wysyła właśnie te bajty.
- KEY-42: Ctrl+Alt z literą niczego nie uruchamia i nie zmienia szkicu ani kursora. Windows zgłasza tak AltGr. Test naciska wszystkie litery poza J, w turze i poza nią, w pustym i zaczętym szkicu. Ctrl+J łamie wiersz także z Alt.
- Błąd usunięty po przeglądzie: Ctrl+Alt+O przełączało rozwinięty widok, Ctrl+Alt+P wchodziło w historię, a Ctrl+Alt z B, D i Y ruszało kursorem, zamykało program przy pustym szkicu i wklejało usunięty tekst.
- W tmux, który nie ma protokołu Kitty, Ctrl+Alt z B, D, G, O, P, S, T i Y nie zmieniło ekranu. Ctrl+Alt+M jest tam tym samym co Alt+Enter i łamie wiersz.

## Zawieszenie terminala

Wiersz: KEY-37
Data: 2026-12-23
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Na macOS Ctrl+Z zatrzymuje tylko terminal, a `fg` go wznawia. Na Windows Ctrl+Z cofa edycję: test przeszedł w przebiegu 51495962497 (`cli.yml`, `windows-latest`, `a63fd238`).
Test: przebieg w tmux; CLI `ctrl_z_suspends_the_terminal_and_on_windows_undoes`.

- `agent` uruchomiony z powłoki bash. W trakcie tury Ctrl+Z zatrzymało proces terminala (stan `T`), a serwer sesji działał dalej i zapisał koniec odpowiedzi do dziennika. `fg` pokazało całą odpowiedź i zaczęty szkic.

## Wysiłek, model i szybkość

Wiersze: KEY-38, KEY-39, KEY-40
Data: 2026-12-24
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Option+T, Option+P i Option+O działają w terminalu i w sesji `agent` w oknie, a szkic zostaje.
Test: `serve-model-keys.e2e.ts` „KEY-38 KEY-39 KEY-40…” i „PKEY-08 and KEY-24…”, `composer-line-keys.test.ts` „KEY-38 KEY-39 KEY-40…”; przebieg w tmux.

- Option+T zmieniło wysiłek na xhigh, potem max, także w `settings.json`. Option+P otworzyło wybór modelu, Escape go zamknęło. Option+O przeszło w oknie przez fast, ultrafast i standard, a w terminalu włączyło fast.
- Terminal: `†` i `π`, które macOS wpisuje dla Option+T i Option+P w układzie US, działają jak skróty.
- Okno na macOS przyjmuje Option+O, T, P, D i Y tylko, gdy układ wpisuje z nimi `ø`, `†`, `π`, `∂`, `¥` albo samą literę. Polskie `ó` i tureckie `₺` zostają tekstem. To pokazał test jednostkowy z podanym znakiem, nie przełączony układ klawiatury.
- Ctrl+P w oknie jest teraz historią (KEY-33), więc następny przypięty model ma Option+Shift+P, jak w CLI.

## Vim i transkrypt

Wiersz: KEY-41
Data: 2026-12-23
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Tryb Vim i klawisze przeglądania transkryptu działają w terminalu.
Test: przebieg w tmux; CLI `transcript_mode_moves_and_selects_with_vim_keys`, `transcript_select_mode_scrollback_dump_editor_and_raw_mode`, `vim_mode_toggle_esc_to_normal_and_motions_and_operators`.

- Tmux: `/vim`, Escape, `0`, `dw`, `u`, `dd`, `i`. Shift+Up w pustym polu otwiera tryb transkryptu, `v` transkrypt w edytorze, `[` zapisuje transkrypt do historii przewijania terminala, `q` zamyka tryb.
- Testy: H, J, K, L, W, B, `{`, `}`, S, Spacja, V, Shift+V i Y, z treścią, którą dostaje schowek.
- Błąd usunięty przy okazji: tryb transkryptu liczył wiersze od góry, a czytał i zaznaczał od dołu. `y`, `V`, `w`, `b`, `{`, `}` i Enter na linku trafiały w inny wiersz niż podświetlony.

## Wysłanie wszystkiego od razu

Wiersz: KEY-43
Data: 2026-12-24
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: W trakcie tury Ctrl+Enter i Ctrl+X Ctrl+S wysyłają szkic i wszystkie czekające wiadomości od razu, w terminalu i w oknie na macOS.
Test: `serve-follow-ups.e2e.ts` cztery testy „KEY-43…”, `composer-send.test.ts` i `composer-send-now.test.ts` „KEY-43…”; CLI `send_now_delivers_everything_waiting`, `ctrl_x_ctrl_s_sends_now_even_after_an_auto_mode_denial`, `a_window_sends_everything_waiting_now_and_moves_only_a_running_job_to_the_background`; przebieg w tmux.

- Podstawiony model trzymał odpowiedź otwartą. Po skrócie następne żądanie przyszło od razu i miało obie czekające wiadomości oraz szkic.
- Tmux wysyła zwykłe Ctrl+Enter jako Enter, więc przebieg użył dwuklawiszowego skrótu. Ctrl+Enter sprawdzono sekwencją `ESC [13;5u`, którą wysyłają terminale rozróżniające te klawisze.
- Na Windows i Linuksie Ctrl+Enter w oknie jest drugim sposobem wysłania (CHAT-17), a wysłanie od razu ma Ctrl+X Ctrl+S.
- Wiadomość z plikiem albo czekające polecenie nie mogą wejść w trwającą turę. Skrót ją wtedy kończy, a kolejka idzie dalej. W oknie pokazał to test z czekającym `/context`. Wiadomości z plikiem nie sprawdzono.
- Kolejka okna: dwie wiadomości, które stały za usuniętym `/context`, i szkic doszły do modelu w jednym żądaniu, po kolei.
- Błąd usunięty po przeglądzie: wiadomość usunięta z kolejki albo wysłana osobno, gdy poprzednia była w drodze, szła mimo to, czasem drugi raz. Teraz każda opuszcza kolejkę na początku własnego wywołania. Test jednostkowy.
- Starszy Agent CLI nie zna `send_now`. Okno wysyła mu te wiadomości i szkic jako steer. Kopia testu z CLI bez tego polecenia (SHA-256 `32641b3b16b5234e709bfbbc763aa408c8072d53d75606d120ca4f5434aa0a15`) przeszła: model dostał wszystkie trzy, po swojej bieżącej odpowiedzi.

## Formularz pytania po zmianie CLI z 2026-12-23

Wiersze: PKEY-05, TOOL-20
Data: 2026-12-23
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042` z `4b7accd3`.
Wynik: Formularz okna działa z nowym CLI. Kod formularza się nie zmienił, testy dostały nowe odpowiedzi CLI i jeden nowy przypadek.
Test: `serve.e2e.ts` „TOOL-20 PKEY-05: Decline ends the turn…”, „SES-01…”, „TOOL-20: print and headless…”, `serve-question-files.e2e.ts` „PKEY-05…” i „CHAT-37…”, `serve-answer.e2e.ts`, `question.e2e.ts`.

- **Decline** zamyka formularz i kończy turę jako anulowaną, bez następnego żądania do modelu. Kolejna wiadomość zaczyna zwykłą turę, a model widzi w niej, że pytanie odrzucono.
- Pytanie z podglądem opcji CLI odrzuca, zanim okno je dostanie. Model czyta powód i pyta jeszcze raz bez podglądów.
- Odpowiedź z terminala i z okna rozstrzyga raz. Wielokrotny wybór, własna odpowiedź i pliki dochodzą do modelu.
