# Klawisze paneli sesji CLI w ADE

Wiersze: PKEY-01, PKEY-02, PKEY-03, PKEY-04, PKEY-05, PKEY-06
Data: 2026-12-21
Rewizja: ADE 0.1.138, Studio, macOS ARM64. Testy Playwright uruchamiały prawdziwy `agent serve` (`cmd559/cli/target/debug/agent`, SHA-256 `9f8f83292ebb5758f8898f7b7175cc2bdb649d34cf7099b28c8f21064d2813ff`) z modelem HTTP zwracającym przygotowane odpowiedzi. Każda próba miała własny katalog domowy i projekt.
Test: Na Studio w katalogu `/tmp/ade-622-47a0/win559/pkey/ade/web` wykonano `bunx playwright test e2e/panel-keys.e2e.ts e2e/serve-question-files.e2e.ts -g 'PKEY-0[126]'`. Dzienniki znajdują się w `/tmp/ade-622-47a0/win559/`.
Wynik: Na Keys559.app przeszły 3/3 próby w 44,9 s (`pkey-keys.log`). Vitest dla `src/composer-request.test.tsx src/composer-hotkeys.test.ts src/question*.test.*` zakończył 61/61 testów pomyślnie (`pkey-unit.log`). W istniejącym pliku testowym CLI `agent-4d199924dd61ca23` uruchomiono podzbiór testów ask, btw, trust, uprawnień i nazwy pliku planu. Wynik wyniósł 14/14 (`pkey-rust.log`).

Na podpisanej Voice559.app (SHA-256 `f6af44cab9189fda9e81075c035c93dabf6fff181622dba3b868c40181c4d8a1`) użyto `bunx playwright test e2e/{panel-keys,serve-preferences,serve-controls,serve-question-files}.e2e.ts -g 'PKEY-0[1256]|CMD-29: review|/trust and /untrust' --timeout 80000`. W pierwszej serii przeszło 6 z 12 scenariuszy. W pozostałych po asercjach proces ADE przekroczył czas zamykania (teardown watchdog). Przy powtórkach z `--last-failed` kolejno przeszły 4 z 6, 1 z 2 i 1 z 1. Każdy z 12 przypadków ma udany przebieg na tej samej paczce. Powód okresowych problemów z zamykaniem pozostaje nieustalony. Dzienniki: `pkey-voice.log`, `pkey-voice2.log`, `pkey-voice3.log` i `pkey-voice4.log`.

## PKEY-01 i PKEY-02

W terminalu wspólna ścieżka `App::panel_key` w `cli/src/tui/panels.rs` przekazuje Esc zamiast Ctrl+C, zachowując informację o Ctrl+C dla `/btw`. W ADE skrót przechodzi przez obsługę Escape w oknach i menu. Pozostawiono kopiowanie zaznaczonego tekstu, własne klawisze terminala i nagrywania głosu. Próba zamknęła `/help` i otrzymała następną odpowiedź w tej samej sesji.

Test karty zgody wysłał 1, 2 i Enter zaraz po wstawieniu przycisków do dokumentu. Następnie 3, Esc i Ctrl+C odrzuciły trzy kolejne próby zapisu do pliku. Zgody przez strzałki i Enter, 1 i 2 dopisały dokładnie po jednym wierszu. Obserwator potwierdził pojedyncze rozstrzygnięcie każdego żądania. Decyzja 2 to `allow_always` w zakresie oferowanym przez CLI, w tej próbie dla sesji. Zmiana nie rozszerza uprawnień poza zakres z serwera.

## PKEY-03

Po otrzymaniu planu z `ExitPlanMode` terminal pokazał Plan ready. W ADE klawisz 1 otworzył ustawienia świeżej sesji z fokusem na Start. Esc przywrócił listę decyzji. Strzałki i Enter ponownie otworzyły wybór. W próbie zmieniono wysiłek w prawo i w lewo, otwarto listę modeli i wybrano model. Start uruchomił implementację planu bez historii poprzedniej rozmowy. Osobny wybór implementacji w tej sesji zachował wcześniejsze wiadomości. Klawisz 2 zapisał `ORCHARD_PLAN.md` z dokładną treścią planu. Test nazwanego eksportu potwierdził też ochronę przed nadpisaniem cudzego pliku. Klawisze 3 i Esc pozostawiły sesję w planowaniu. Przycisk Done zamyka podgląd bez zmiany decyzji.

## PKEY-04

W terminalu Esc po 400 ms pozostawiło pliki projektu niezaładowane. W oknie Enter na świadomie wybranym przycisku Done zamknął prośbę bez przyznania zaufania. Naciśnięcie N na pytaniu wyświetliło „Project files stay unloaded for now. /trust loads them.”. Y zatwierdziło jednostkowy token zwrócony przez `/trust`. Próba potwierdziła wpływ na listę umiejętności, instrukcje i skrypt po zapisie. Po `/untrust` rozszerzenia przestały działać. Nową prośbę zatwierdzono Enterem z początkowej pozycji. Klawisze nawigacji, modyfikatory i stan kompozycji tekstu nie potwierdzają zaufania. Obowiązuje ochrona przez pierwsze 400 ms zgodna z `App::trust_key`.

## PKEY-05

W prawdziwej sesji `AskUserQuestion` strzałka w prawo otworzyła drugie pytanie. Po wpisaniu Sack strzałka w lewo przesuwała kursor w polu, a Enter wrócił do pominiętego pierwszego pytania. Strzałki w pionie przeniosły fokus, a spacja wybrała Apples. Ctrl+V dołączył wygenerowany w pamięci obraz PNG z podstawionego schowka strony. Test poczekał na potwierdzenie przesłania pliku. Enter wysłał formularz, a następne żądanie modelu zawierało obie odpowiedzi. Test nie modyfikował schowka systemowego.

## PKEY-06

W `/btw` Enter na samych spacjach nie zwiększył liczby żądań. Strzałki góra i dół oraz PageUp i PageDown przesuwały treść. Enter wysłał pytanie uzupełniające. Tab przeniósł ostatnią odpowiedź do szkicu i zamknął panel. Przy wstrzymanej odpowiedzi Ctrl+C przerwał żądanie, pozostawiając widoczny panel. Esc zamknął go, a szkic pozostał pusty.
