# Terminal: próba z vim i codex, klawiatura kitty, wygląd Ghostty i wyjście po restarcie

Wiersze: TERM-04, TERM-05, TERM-08, TERM-09

Data: 2026-12-26

Rewizja: gałąź `ade-terminal` na `main` `801954bf`; przebiegi CI na starszych `37bbd230` i `215691b7`. Próba: paczka debug sprzed rebase, drzewo `da7eb70b`, ten sam kod terminala. MacBook Pro M1 Max, macOS 27.3.1, układ polski programisty. Vim 9.1, Neovim 0.13.0, codex 0.180.0 z atrapą dostawcy modelu w pustym HOME, bez konta i sieci.

Test: Próbę prowadził jednorazowy skrypt Playwright na oknie CEF z prawdziwym PTY. Zwykłe klawisze i mysz szły przez CDP. Martwe klawisze i litery z Option szły jako zdarzenia NSEvent z kodem klawisza do widoku strony, przez NSTextInputContext i układ klawiatury systemu, jak z klawiatury. Okno stało za innymi oknami i miało własny schowek. Wynik czytano z plików, które zapisał vim lub powłoka, ze schowka i ze zrzutów ekranu.

Wynik: Próba przeszła. Znalazła jeden błąd: na macOS nie dało się zaznaczyć tekstu nad programem, który przejmuje mysz. Jest naprawiony (commit „select terminal text over a program that takes the mouse”).

## Próba

| Co | Vim i Neovim | Codex |
| :- | :- | :- |
| Klawisze | Vim: Escape, Ctrl+A zwiększył 41 do 42, `yyp`, Ctrl+W `v`, `:wqa`. Neovim: mapowania `<S-CR>`, `<C-i>` i `<C-S-a>` zadziałały, a Tab pozostał tabulatorem. | Shift+Enter dodał nowy wiersz, trzy razy Ctrl+C zakończyło program, powłoka działała dalej. |
| Martwe klawisze | Option+U, O dało `ö`; Option+S i Option+E dały `ś` i `ę`; w pliku jest `öśęx`. W `cat` Option+`, spacja dało sam znak akcentu. | Option+U, A i dwie litery z Option dały `alpha äśę`. |
| Wklejanie | Cmd+V w trybie wstawiania wkleiło dwa wiersze z wcięciem bez zmian. | Cmd+V wkleiło `pasted-text`. |
| Mysz | Kliknięcie przeniosło kursor, przeciągnięcie zaznaczyło słowo w trybie wizualnym, kółko przewinęło do wiersza 4. | Codex dostaje przeciągnięcie, więc Cmd+C nic nie kopiuje. |
| Zaznaczanie | Option z przeciągnięciem i Cmd+C skopiowały `row 5 alpha beta gamma`. Przed poprawką schowek się nie zmienił. W powłoce podwójne kliknięcie zaznaczyło całe `pick-this-word`. | Option z przeciągnięciem i Cmd+C skopiowały sześć wierszy ekranu. |
| Zmiana rozmiaru | Podział zmienił 45x13 na 20x13; vim dostał nowy rozmiar i zawinął wiersze od nowa. | Tekst zawinął się w 20 kolumnach, a po zamknięciu podziału wrócił do 45 bez śladów starego układu. |

Klawisze w vim i Neovim oraz wklejanie w vim pochodzą z wcześniejszego przebiegu na Studio, z paczki tej samej gałęzi. Terminal miał tam kolory, czcionkę i kursor z testowej konfiguracji Ghostty. W tym samym przebiegu aplikację zabito sygnałem SIGKILL, gdy działał Neovim. Po starcie karta pokazała dawne wyjście, a nowa powłoka stała w tym samym katalogu i przyjmowała polecenia.

## Testy, które zostają

Każdy nowy test pada na paczce `main` `e95c620e` i przechodzi na tej gałęzi.

| Test w `ade/web/e2e` | Błąd na `main` | macOS | Ubuntu 24.04 | Windows |
| :- | :- | :- | :- | :- |
| `terminal-kitty` (TERM-09) | terminal nie odpowiada na pytanie programu o protokół (`CSI ? u`) | przeszedł | przeszedł | pominięty, używa powłoki POSIX |
| `terminal-ghostty` (TERM-08) | terminal odpowiada własnymi kolorami | przeszedł | przeszedł | pominięty, Ghostty nie ma wersji na Windows |
| `terminal-restart` (TERM-04), powłoka POSIX | nie ma katalogu `terminal-tabs` | przeszedł | przeszedł | pominięty |
| `terminal-restart` (TERM-04), ConPTY | sprawdzone na macOS odpowiednikiem, który udaje start ConPTY | pominięty | pominięty | przeszedł |
| `terminal-tabs` (TERM-05), zaznaczanie nad programem z myszą | schowek bez zmian | przeszedł, Option | przeszedł, Shift | pominięty, używa powłoki POSIX |

Całość na Bonkerze, który od `main` `37bbd230` zastępuje Playwrighta: filtr `terminal` na macOS 30 przeszło i 1 pominięty, na Ubuntu 29 i 2, na Windows 10 i 21 (przebieg 51999822039). Testy terminala z `window.e2e.ts`: na macOS 13 z 13. Na Ubuntu 13 z 13 i na Windows 5 oraz 8 pominiętych, tam jeszcze na Playwrighcie (przebieg 51992527677). Rust `ade-core` i `ade-tauri`: 2499 z 2499. Vitest: 3169 przeszło, 2 pominięte.

`terminal-kitty` raz padł na macOS. Bonker klika w pierwszych klatkach nowego okna, gdy terminal go jeszcze nie wypełnia, i w 2 z 40 prób kliknięcie zabrało mu fokus. Test czeka teraz na fokus, który okno nadaje samo: 40 z 40 prób, potem 12 z 12 na macOS i 5 z 5 na Ubuntu (przebieg 52003789187). Tak samo klikają cztery starsze testy: trzy w `terminal-tabs.e2e.ts` i „a detached terminal keeps the shell” w `window.e2e.ts`. W tych przebiegach żaden nie padł.

## Pomiary

Tryb `--bench-terminal` paczek release, rundy na przemian A B i B A, ekran wirtualny 1920 × 1080 przy 120 Hz. A to `main` `e95c620e` (SHA-256 programu `c8436014`), B to ta gałąź (`044dcfb2`). W B wyjście idzie też na dysk. Mediana, w nawiasie zakres.

| Metryka | `main` | ta gałąź | Limit z `ade/scripts/bench.sh` |
| :- | -: | -: | -: |
| odstęp klatek p95 przy zalewie wyjściem, ms | 9,9 (9,6-10,0) | 10,0 (9,7-10,1) | 10,2 |
| przyjęte wyjście, MB/s; źródło daje 10 | 10,0 (9,5-10,0) | 10,0 (9,4-10,0) | brak |
| echo klawisza p95, ms | 1,8 (1,5-8,3) | 1,8 (1,6-11,3) | 11,1 |
| pamięć aplikacji z 16 pełnymi terminalami, MB | 1128 (1088-1147) | 1128 (1070-1188) | 1150 |
| CPU aplikacji od startu do 16 terminali, s | 9,1 (8,6-9,2) | 9,0 (8,5-9,4) | brak |
| pamięć rdzenia Rust z 16 terminalami agentów, MB | 89 | 38 | brak |

Pierwsze trzy wiersze mają po 15 prób na paczkę, pamięć i CPU po 9. Ostatni wiersz to osobny test w procesie rdzenia, trzy pary na przemian. Obciążenie wynosiło od 6 do 37, a zasada z `plans/ade.md` każe mierzyć poniżej 2,5. Liczby pokazują więc, że wersje się nie różnią, a nie jak szybki jest spokojny komputer. Jedna próba B przekroczyła limit echa (11,3 ms).

W co najmniej 16 z 30 próbek `ps` pominął żywy proces albo podał dla niego zero, zwykle dla renderera. Pamięć i CPU liczą wtedy jego ostatnią wartość, starszą najwyżej o 0,6 s. `ade/web/bench/run.ts` tego nie robi i może zaniżyć pamięć o połowę.

## Granice

- Zdarzenia klawiszy powstały w procesie aplikacji. Nikt nie naciskał klawiatury palcami.
- Codex nie rozmawiał z prawdziwym modelem, więc próba nie obejmuje jego odpowiedzi.
- Na Windows nie sprawdzono klawiatury kitty ani zaznaczania z Shift.
- Dawna aplikacja gpui zaznaczała nad programem z Shift także na macOS. xterm zna tam tylko Option, tak jak iTerm2.
- Aplikacja nie ustawia `LANG`. Na macOS 27 zsh dostaje `C.UTF-8` z `/etc/zprofile`, ale bash i fish mają pustą wartość i vim czyta w nich pliki jako latin1. Tak samo jest na `main`.
