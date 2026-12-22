# Okno rozmowy z własnym terminalem i panelami

Wiersze: WIN-58
Data: 2026-12-21
Rewizja: ADE 0.1.138 ze zmianami roboczymi na Studio. SHA-256 programu Hooks622.app na macOS ARM64 to `722fa4b74786b737b8e01a12a9d6a970f8f54d27caadd850a706541534d04c2f`. Wzorzec to T3 Code 0.1.18-nightly.20261220.6517, `ThreadPopoutHost.tsx`.
Test: W `ade/web` wykonano `bun run e2e e2e/window.e2e.ts e2e/thread.e2e.ts -g 'WIN-58|WIN-59 returning|a detached terminal keeps|a detached chat stays'` z ADE_APP wskazującym podpisaną paczkę CEF. Testy używają odrębnych katalogów domowych. Próba powłoki uruchamia /bin/sh w repozytorium tymczasowym.
Wynik: 8/8 w 46,6 s na Studio w `/tmp/ade-622-47a0/lane622/hooks.log`. W starszej paczce Combined622.app w `pop/before.log` brakowało przełącznika szczegółów.

- Wyłączona opcja Labs blokuje przypisany skrót i ukrywa akcję w palecie, menu tytułu oraz menu bocznym. Po włączeniu każde z czterech wejść pozwala odłączyć rozmowę. Powrót działa także po wyłączeniu opcji w trakcie pracy.
- W osobnym oknie przycisk otwiera szczegóły, Escape je zamyka, a prawy panel wyświetla kolejno Diff, Files i Overview dla odłączonego wątku. W tym czasie główne okno nie pokazuje drugiej kopii rozmowy.
- W odłączonym wątku powłoka zapisuje PID w katalogu sesji. Dwa użycia Cmd+J ukrywają i przywracają terminal, zachowując PID. Przed powrotem w oknie głównym nie ma jego widoku. Po powrocie ta sama powłoka ponownie zapisuje ten sam PID. Osobne próby chronią historię terminala i aktualną sesję podczas odłączania i zwrotu.
- Próby dotyczą zachowania okien i PTY na macOS. Nie wykonano nowego porównania pikselowego odłączonego okna z T3 Code. Pomiary wyjściowego menu tytułu opisano w `window-nav32.md`.
