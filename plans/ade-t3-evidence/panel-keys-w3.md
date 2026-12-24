# Klawisze formularza pytań, zgody i paneli sesji (fala 3)

Wspólne dla sekcji niżej:

- Okno: `Agent.app`, wersja 0.1.138, debug, podpis ad hoc, macOS ARM64. SHA-256 `Contents/MacOS/ade-tauri`: `6d6341d381a27d4d5b76cd9c6ef9a35dbccd2dfcbcd9aa1db0644fc15cbdad8c`. E2E: `ADE_APP=…/ade-tauri bunx playwright test`, osobny HOME dla każdego testu.
- CLI: `agent` 0.1.160 z tej gałęzi, SHA-256 `2b973149bc91fa7ad64d5ae085f634c167c7249aab6c85444c0968a39e5bf5c9`. Terminal: prawdziwe `agent` w tmux (`-L ade-w3-composer`), pusty HOME, `TERM=xterm-256color`. Obrazy: osobny pseudoterminal z `TERM_PROGRAM=ghostty`, bo tmux nie przekazuje grafiki Kitty.
- Podstawione: dostawca modelu (lokalny serwer HTTP ze skryptem odpowiedzi), edytor (skrypt w `$VISUAL`), w `question.e2e.ts` agent ACP. Schowka systemu nie użyto.
- Nie sprawdzono w tym przebiegu: Windows i Linux. Testy e2e z tego pliku uruchamia tam `tauri.yml`, testy CLI `cli.yml`.

Przebiegi na Studio, 2026-12-23. Ostatni punkt jest z 2026-12-24, po poprawkach z przeglądu:

- E2E, jeden proces, port 47600: 25 z 25 testów wymienionych wierszy i sąsiednich, 3,3 min.
- Wcześniejszy przebieg 22 plików e2e, które pokazują pytania, zgody i panele (aplikacja SHA-256 `ed08c37d1064900223188d78f84f8dbdd45d2c04b4bbfab49c7bd1a3c1832a74`): 228 przeszło, 3 pominięte na stałe, 7 zawiodło. „PKEY-32” znalazł błąd: po zmianie nazwy wyszukiwarka traciła fokus. Został usunięty. Cztery testy wykonały kroki, ale aplikacja przekroczyła czas zamykania (`shutdown failed (teardown watchdog)`, znany z `composer-keys-w3.md`). W jednym CEF nie wystartował w 30 s. W „SES-06: popping the chat out…” karta sesji pod kursorem zasłoniła menu, przyczyny nie ustalono. Wszystkie siedem przeszło w ostatnim przebiegu.
- Terminal: skrypt w tmux i pseudoterminalu przeszedł w całości w jednym przebiegu.
- CLI: `cargo fmt --check`, clippy i `cargo test --locked` bez błędów (1420 testów, 5 pominiętych na stałe). `cargo xwin clippy --target x86_64-pc-windows-msvc --all-targets --locked -- -D warnings` bez uwag, przed ostatnią poprawką `from_event` w `keybindings.rs`. To kompilacja, nie uruchomienie.
- Okno: `cargo test -p ade-tauri` 1818 testów, clippy i fmt bez błędów; Vitest 3049 testów, lint, format i typy bez błędów.
- Ponowny przebieg 2026-12-24 (aplikacja SHA-256 `cfc2c930ba463618cbff297f939298da15ab195d08e59bee0ba4900544bc5b60`, CLI `fdd661d7341eb3e37762f3337fefef9bcd62f93254183af8b42539fa5496e1bf`): całe pliki `serve`, `serve-answer`, `serve-question-files`, `question`, `panel-keys`, `serve-picker`, `serve-panels` i `keys`, jeden proces, 143 z 143.

## Formularz pytań

Wiersze: PKEY-27, PKEY-35
Data: 2026-12-23
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Formularz okna ma teraz podsumowanie po ostatnim z kilku pytań i klawisze terminala. Wcześniej ostatnie pytanie wysyłało odpowiedzi od razu, a Tab, Ctrl+N, Ctrl+P, Alt+Enter, Ctrl+J i cyfra pola własnej odpowiedzi nie działały.
Test: `serve-question-files.e2e.ts` „PKEY-27 PKEY-35…” i „PKEY-05…”, `question.e2e.ts` „CHAT-44 SES-06…”, `question.test.ts`; CLI testy w `cli/src/tui/ask.rs`; przebieg w tmux.

- Podsumowanie w obu miejscach: nagłówki pytań z odpowiedziami albo „Not answered”. ↑ ↓ wybierają „Submit answers” i „Cancel”, ← i Shift+Tab wracają do ostatniego pytania. 1 wysłało odpowiedzi, a model je dostał. Sekret okno pokazuje jako „Hidden”.
- 2, Enter na „Cancel” i Esc odrzuciły pytania i zakończyły turę. Do modelu nie poszło żadne kolejne zapytanie.
- Cyfra wybiera opcję, a w pytaniu z wieloma odpowiedziami przełącza ją. Cyfra po ostatniej opcji otwiera własną odpowiedź: w oknie zawsze, w terminalu tylko w pytaniu z jedną odpowiedzią.
- Tab i Shift+Tab na opcji zmieniają pytanie. W polu własnej odpowiedzi terminal ich nie używa do zmiany pytania, a w oknie przenoszą fokus jak w każdym polu.
- Pisanie na opcji zaczyna własną odpowiedź od tego znaku. Shift+Enter, Alt+Enter i Ctrl+J złamały w niej wiersz.
- Ctrl+G otworzył własną odpowiedź w `$VISUAL`. To zostaje w terminalu, jak w KEY-32.
- Ctrl+N i Ctrl+P w oknie działają jak strzałki tylko na macOS. Na Windows i Linuksie te skróty ma aplikacja (nowa sesja, plik).
- Przycisk „Submit answers” na ostatnim pytaniu nadal wysyła od razu, bez podsumowania.

## Wysokie pytanie i wysoka prośba o zgodę

Wiersz: PKEY-36
Data: 2026-12-23
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Pytanie i polecenie wyższe niż ramka przewijają się, a odpowiedzi zostają widoczne. Opcja poza ekranem najpierw się pokazuje. W oknie karta zgody rosła wcześniej bez granicy.
Test: `serve-question-files.e2e.ts` „PKEY-36…”, `panel-keys.e2e.ts` „PKEY-36…”; przebieg w tmux.

- Okno, zgoda: polecenie z 80 linii. PageDown, PageUp i kółko przewinęły tekst, a cztery odpowiedzi były cały czas w całości na ekranie.
- Okno, pytanie: 80 akapitów. Enter i spacja na opcji poza ekranem tylko ją pokazały. Enter na widocznej opcji ją wybrał. Przycisk wysłania był cały czas widoczny.
- Terminal: pytanie z 200 słów na ekranie 110×16 i polecenie z 90 linii na 110×40, te same klawisze i kółko z tym samym wynikiem.

## Prośba o zgodę

Wiersz: PKEY-31
Data: 2026-12-23
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Karta zgody w oknie ma teraz litery Y, A i N, czwartą odpowiedź z notatką oraz Tab. Wcześniej miała tylko cyfry 1–3, a notatki nie dało się dodać.
Test: `panel-keys.e2e.ts` „PKEY-31…” i „PKEY-02…”; CLI `a_permission_answer_carries_a_note_and_option_four_says_what_to_do_instead`, `a_window_answers_a_permission_with_a_note_for_the_agent`; przebieg w tmux.

- 4 z notatką: polecenie się nie wykonało, a model dostał „The user denied this tool call and said what to do instead: …”. Tura szła dalej.
- Tab przy „Allow once”: polecenie się wykonało, a model dostał „Note on the tool call I approved: …”.
- Y i 1 pozwoliły raz, A na sesję (następne takie polecenie nie pytało), N odrzuciło i zakończyło turę.
- W notatce litery i cyfry są tekstem. Shift+Enter łamie wiersz, Esc wraca do odpowiedzi i zostawia tekst.
- Notatkę widzi tylko okno dołączone do sesji. Edytor mówiący ACP dostaje trzy odpowiedzi jak dotąd. Prośby subagentów w oknie też mają trzy.

## Zapisane sesje

Wiersz: PKEY-32
Data: 2026-12-23
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: `/resume` w oknie pokazuje podgląd, zmienia nazwę, usuwa i filtruje po gałęzi, tymi samymi klawiszami co terminal i przyciskami. Wcześniej tylko wyszukiwał i otwierał.
Test: `serve-picker.e2e.ts` „PKEY-32…”, `hotkeys.test.ts` „PKEY-32…”; CLI `a_window_previews_renames_and_deletes_saved_sessions_like_the_resume_panel`; przebieg w tmux.

- Trzy sesje na gałęziach `harvest` i `winter`. Ctrl+B zostawił sesje bieżącej gałęzi, Ctrl+A przełączył folder i wszystkie foldery, spacja i Ctrl+P pokazały ostatnie wiadomości, Esc zamknął najpierw podgląd.
- Ctrl+R zmienił nazwę. Terminal tej samej sesji pokazał ją w swoim `/resume`.
- Ctrl+D pyta. Inny klawisz zostawia sesję, D albo Enter usuwa. Plik sesji znikł z dysku, pozostałe zostały. To samo zrobił przycisk.
- Sesji własnej, otwartej gdzie indziej i podanej niepełnym numerem CLI nie usuwa. Okno z ograniczonym dostępem dostaje odmowę. Sekret w podglądzie jest zasłonięty.
- Ctrl+B na liście sesji ma pierwszeństwo przed przełącznikiem paska bocznego.

## Panel /memory

Wiersz: PKEY-29
Data: 2026-12-23
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Ctrl+E i Ctrl+G na dokumencie otwierają go w edytorze: w terminalu w `$VISUAL`, w oknie w edytorze aplikacji. Na folderze i przełączniku nic nie robią.
Test: `serve-panels.e2e.ts` „PKEY-29…”; przebieg w tmux.

- Edytor w oknie stawia teraz kursor w tekście. Wcześniej fokus zostawał na ramce okna dialogowego.

## Karty dostawców w /model

Wiersz: PKEY-33
Data: 2026-12-23
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Panel `/model` ma karty „All” i po jednej dla dostawcy. Shift+Tab przechodzi po nich w kółko, w terminalu i w oknie.
Test: `serve-model-keys.e2e.ts` „PKEY-33…”; przebieg w tmux.

- Dwóch dostawców: `fixture` (2 modele) i `orchard` (3 w oknie, 2 w terminalu). Fokus zostaje w wyszukiwarce, a wybór `orchard/plum` zmienił model sesji.
- Wybór modelu pod polem wiadomości zachowuje zachowanie T3 Code: Shift+Tab przenosi fokus na listę dostawców.

## Podgląd obrazu

Wiersz: PKEY-30
Data: 2026-12-23
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Wklejony obraz ma miniaturę i podgląd. W oknie miniatura w szkicu nie dawała się wcześniej otworzyć.
Test: `serve-model-keys.e2e.ts` „KEY-08 EVT-15…”; CLI `an_image_with_a_hidden_character_in_its_file_name_keeps_its_thumbnail_and_preview`, `everything_above_an_open_dialog_is_dimmed_until_it_closes`, testy w `thumbnails.rs`; przebieg w pseudoterminalu.

- Okno: Enter i kliknięcie miniatury otworzyły obraz 10×10, Esc go zamknął, a szkic został.
- Terminal: po wklejeniu ścieżki obrazu `agent` wysłał grafikę Kitty. Kliknięcie obrazu w transkrypcie otworzyło podgląd z tą samą grafiką, a Q go zamknął.
- Z `AGENT_IMAGE_THUMBNAILS=0`, `TMUX` albo `STY` ten sam obraz dał sam tekst `[Image #1]`, bez grafiki.
- Ruch myszy bez przycisku nie otwiera niczego: nad linkiem w terminalu pokazuje jego adres i zmienia wskaźnik. To pokazał test jednostkowy.
- Enter, Q i Esc zamykają podgląd, inne klawisze go zostawiają, a O otwiera plik na komputerze terminala. To pokazał test jednostkowy.

## Nazwy klawiszy w keybindings.json

Wiersz: PKEY-28
Data: 2026-12-23
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Każda nazwa, którą CLI pokazuje, wczytuje się jako ten sam klawisz. Przeszło na macOS i na Windows, a tam także ostrzeżenie Windows Terminal (przebieg 51495962497 (`cli.yml`, `windows-latest`, `a63fd238`)).
Test: CLI `a_key_is_read_back_from_the_name_it_is_shown_with`, `a_key_windows_terminal_keeps_for_itself_gives_a_warning_there`.

- Sprawdzono 25 klawiszy z siedmioma zestawami klawiszy pomocniczych, także małymi literami.
- Błędy usunięte przy okazji: skrót „Shift+Tab” nigdy nie pasował do naciśnięcia, bo terminal podaje przy nim Shift. „+”, Insert i F1–F24 były pokazywane pod nazwą, której CLI nie wczytywało.

## Klawisze i mysz w konsoli Windows

Wiersze: PKEY-34, MOUSE-04
Data: 2026-12-23
Rewizja: gałąź `ade-w3-composer`, baza `32d7a042`.
Wynik: Dekoder przeszedł testy na macOS, a kod Windows clippy dla `x86_64-pc-windows-msvc`. Na prawdziwej konsoli Windows przeszły wszystkie cztery testy (przebieg 51495962497 (`cli.yml`, `windows-latest`, `a63fd238`)).
Test: CLI `every_named_key_is_the_same_key_from_a_sequence_and_from_a_key_record`, `every_mouse_button_and_wheel_direction_is_a_mouse_event`, `a_mouse_report_cut_short_types_nothing`, na Windows także `a_raw_console_gives_an_empty_paste_and_the_keys_around_it`.

- 24 sekwencje nazwanych klawiszy z sześcioma zestawami klawiszy pomocniczych dały to samo naciśnięcie z sekwencji i z natywnego zapisu klawisza. Samotny Esc po ciszy jest klawiszem Esc.
- Naciśnięcie, puszczenie, przeciąganie, ruch i cztery kierunki kółka dają zdarzenia myszy z Shift, Alt i Ctrl.
- Błąd usunięty przy okazji: raport ucięty zaraz po `ESC [` wpisywał `[` z Alt. Teraz nic nie wpisuje, gdy konsola wysyła natywne zapisy klawiszy.
