# Oddzielna historia, diff i terminal linii

Wiersze: WIN-62, WIN-66
Data: 2026-12-21
Rewizja: ADE 0.1.138 ze zmianami roboczymi na Studio. SHA-256 programu Next622.app to `115467e5d798552193d71ce1e4c74c8ab1ff3930763ac89469885c635ec725d8`. Wzorzec linii jest w `ade/src/main.rs` i `ade/src/ui/lane.rs`. T3 Code 0.1.18-nightly.20261220.6517 nie ma tej funkcji ADE.
Test: `ade/web/e2e/window.e2e.ts`, Playwright przez CDP, tymczasowy magazyn i lokalny agent ACP `--fake-agent`.
Wynik: W `/tmp/ade-622-47a0/lane622/next.log` na Studio przeszło 11 z 12 prób, w tym obie próby WIN-66 i test śledzenia fokusu przez Diff. Test przywracania linii po zapisaniu stanu przeszedł następnie 3/3 w `retry.log`.

## WIN-62

Menu sesji otwiera drugą rozmowę obok czatu. Test mierzy położenie obu paneli i sprawdza ich niezależne tytuły, zapisane wiadomości i szkice. Cmd+Enter przenosi fokus do istniejącego edytora. Oddzielny test tworzy dwa repozytoria Git z różnymi nazwami zmienionych plików. Po przeniesieniu fokusu między edytorami zmienia się nazwa w nagłówku Diff, przy zachowaniu głównego wątku oraz linii. W poprzedniej paczce Combined622.app pozostawał plik z głównego wątku.

Test uruchamiał zamknięcie przez bezpośrednie IPC zaraz po utrwaleniu szkicu. W jednej próbie po ponownym uruchomieniu zabrakło linii. Bezpośrednie IPC omija opróżnienie kolejki układu wykonywane przy skrócie wyjścia. Test wymaga teraz także rekordu układu v2 z linią drugiej rozmowy przed zakończeniem procesu. Nadal wymaga przywrócenia szkicu i linii oraz ostatniej edycji po zamknięciu karty.

## WIN-66

Przycisk + otwiera menu sesji, terminala, plików i przeglądarki. Terminal otwarty z linii ma identyfikator właściciela drugiej sesji. W poprzedniej paczce otrzymywał identyfikator czatu. Z menu kontekstowego test kopiuje identyfikator do pamięci testowej i zamyka sąsiednią linię. Po wysłaniu wiadomości wstrzymującej odpowiedź Cmd+W zamyka aktywną linię. Cmd+Shift+T przywraca ją z aktywnym przyciskiem Stop. Dopiero jego kliknięcie kończy turę. Czat pozostaje przy pierwszej sesji.

## WIN-65, część potwierdzona

Trzy próby przeszły. Po wysłaniu przez Cmd+Enter linia przechodzi do trzeciej rozmowy, a przez Cmd+Alt+Enter do nowej. Zmiana ustawień z drugiego okna uaktualnia rozmiar tekstu i kontrolki kompozytora bez utraty treści. Po ręcznym wybraniu New worktree w nowej linii odtworzony szkic trafia do sesji z nowym katalogiem i plikiem .git. Nie potwierdzono automatycznego utworzenia worktree przy pierwszym wysłaniu bez otwierania selektora, jak w teście GPUI.
