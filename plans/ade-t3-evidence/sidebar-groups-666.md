# Automatyczne grupowanie sesji i forków

Wiersze: BAR-61

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `5461145fde888760de1e8cac55ce7acb66c90e180d5bbf5efc91e5e2c3cc1bc8`, programu `a534b5ddcb4de714cf2b637752aca90d7546d4e2b752e498ccc81d94080d7914`. Podpis aplikacji i archiwum przeszły kontrolę.

Test: W ade/web uruchomiono Playwright `bun run e2e --workers=1 e2e/serve-tasks.e2e.ts e2e/sidebar-running.e2e.ts e2e/side-chat.e2e.ts --grep BAR-61 --timeout=34000` z ADE_APP wskazującym na program z paczki. CLI 0.1.142, SHA-256 `d54c70191cf67ec32bc5bee903773ba433fa650a55c9dce36ed1c4598a6b9eb1`. Osobne katalogi HOME, procesy agent serve i lokalny model testowy.

Wynik: Przeszły wszystkie cztery testy. Pierwsza poprawka obejmowała forki i zapis relacji rodzica, ale test StartSession ujawnił, że CLI pomijało pole started_by. Po zmianie dołączenie przez /tasks do uruchomionej rozmowy umieszcza obie sesje w jednej grupie. Subagent uruchomiony narzędziem Agent i rozmowy poboczne nie tworzą grupy. Pierwszy fork tworzy z rozmową źródłową grupę Source. Po usunięciu forka przez Organize → Remove from group, utworzeniu kolejnego i restarcie przypisany jest tylko nowy fork oraz źródło. Fork w osobnym worktree Git zachował grupę Work źródła po przygotowaniu katalogu. Zestaw cli_sessions::tests w ade-tauri przeszedł siedem prób, w tym brak dopasowania takiego samego identyfikatora na innym hoście. W ade-core sprawdzono również wycofanie zmian przy konflikcie ustawień grup.
