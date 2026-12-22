# Odczyt i nowe rozmowy w worktree

Wiersze: BAR-17, BAR-48, WIN-68

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `f6055badd67618e001a41108c6e34805d2276fb1481d35da20c2587e3bc3cb4a`, programu `340e83ef165904947644a74595e04567c6f2892ead87b15886c6e75173ff0f29`.

Test: Playwright na spakowanej aplikacji z osobnymi katalogami HOME. Lokalne repozytoria Git, serwer agenta i kontrolowane odpowiedzi modelu. Porównanie z T3 Code w `threadActionMenu.logic.ts`, `ChatHeader.tsx` i `ProjectionStore.ts`. W katalogu ade/web uruchomiono `bun run e2e --workers=1 e2e/navigation.e2e.ts e2e/worktrees.e2e.ts e2e/sidebar-running.e2e.ts --grep "BAR-17|WIN-68|BAR-15"` i `bun run e2e --workers=1 e2e/sidebar-running.e2e.ts e2e/sidebar-sections.e2e.ts --grep BAR-48` z ADE_APP wskazującym na program z paczki.

Wynik: Przeszło 7 prób w bar666g-main.log i 3 w bar666g-unread.log. Sprawdzono podpis aplikacji i integralność ZIP. W ade/web przeszły typecheck, lint, fmt i 2627 testów, 2 pominięto (bar666g-final-*.log). W ade przeszły Clippy dla ade-tauri ze wszystkimi celami i ostrzeżeniami jako błędami oraz 5 prób Rust (bar666g-clippy.log, bar666g-core.log, bar666g-rust.log). Logi na Studio w /tmp/ade-663-ui.

- BAR-17. [Nawigacja](../../ade/web/e2e/navigation.e2e.ts) tworzy rozmowę na tej samej gałęzi i w worktree z odłączonym HEAD. Wcześniej druga opcja była niedostępna (bar666g-before.log). [Usuwanie worktree](../../ade/web/e2e/worktrees.e2e.ts) zatrzymano na skrypcie porządkowym. Git nadal zwracał nazwę gałęzi. Menu ukryło akcję i warstwa natywna odmówiła wykonania starego polecenia. Po zwolnieniu skryptu katalog zniknął.
- WIN-68. Nowa rozmowa zachowała katalog, projekt i ograniczenie do trybu planowania. Historia, szkic, załącznik i identyfikator CLI pozostały przy źródle. Sprawdzono zmianę gałęzi po otwarciu menu, zniknięcie katalogu i stan przygotowania. [Wątek prywatny](../../ade/web/e2e/sidebar-running.e2e.ts) z agent serve --no-session pozostał prywatny i nie trafił do indeksu.
- BAR-48. [Sekcje paska](../../ade/web/e2e/sidebar-sections.e2e.ts) przełączają odczyt z wiersza, tytułu, palety i skrótu thread.toggleRead. Dwa szybkie wywołania przywracają stan wyjściowy. Przed poprawką drugie wywołanie nadpisywało pierwsze (bar666f-check.log). Zbiorcza zmiana pomija przerwaną i niedokończoną turę oraz ciche zadanie bez odpowiedzi. Zaplanowana odpowiedź kwalifikuje się do oznaczenia. Podczas zatrzymania odpowiedzi serwera menu ukryło akcję, a bezpośrednia próba zapisu została odrzucona. Po zakończeniu tury zapis się udał.
