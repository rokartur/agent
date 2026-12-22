# Środowiska terminala i ADE

Wiersze: PKEY-17

Data: 2026-12-21

Rewizja: ADE 0.1.138, 31d2733e ze zmianami roboczymi. Studio, macOS, podpisana Alternate559.app (SHA-256 pliku ade-tauri 4b692bf7c62cd97c01031d9125eab9fad1dcc5125ff0c74f147b05317c9e9fde), CLI agent (SHA-256 9f8f83292ebb5758f8898f7b7175cc2bdb649d34cf7099b28c8f21064d2813ff).

Test: W ade/web uruchomiono `bun run e2e e2e/environments.e2e.ts e2e/serve-picker.e2e.ts -g 'PKEY-17|host shortcut|the list is two local files'`, następnie `bun run e2e e2e/environments.e2e.ts --repeat-each=3 -g PKEY-17`, `bun run test src/environment`, typecheck i oxlint pięciu zmienionych plików. W CLI sprawdzono również `tui::client::tests::forgetting_an_environment_removes_only_it_from_this_computers_settings`. Testy korzystają z tymczasowych katalogów domowych i symulacji Tailscale.

Wynik: 4/4 E2E i 3/3 powtórzeń po poprawce fokusu, 70/70 Vitest, 1/1 test klienta Rust. TypeScript i oxlint bez błędów. W ADE Enter na bieżącym środowisku zachowuje sesję. Strzałki przesuwają fokus, Enter na dodawaniu otwiera pole nazwy, a po zapisie fokus trafia na nowy wiersz. Przytrzymanie D nie usuwa wpisu, ruch strzałką anuluje potwierdzenie. Dwukrotne D usuwa zapisaną nazwę i zachowuje etykietę oraz inne ustawienia. Enter na innym hoście tworzy sesję z poleceniem `agent serve --on localhost` i źródłem localhost.

Zakres próby zdalnej obejmuje dwa terminale podłączone do rzeczywistego procesu `agent serve`. Drugi terminal symuluje zdalny komputer. Tylko on dostaje komunikat `forget`, a po zmianie wyboru dostaje `switch`. Osobny test klienta potwierdza zapis w ustawieniach tego komputera. Symulowany host w ADE nie prowadzi aktywnej sesji sieciowej, więc w GUI zweryfikowano polecenie i źródło nowej sesji. Logi na Studio w /tmp/ade-622-47a0/env17 (alt2.log, stable.log, unit.log).
