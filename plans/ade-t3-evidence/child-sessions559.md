# Raporty i kontrola sesji potomnych

Wiersze: AUTO-04

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Studio macOS ChildrenB559.app SHA-256 ade-tauri `deded452aa1264c26b00375aceb84d29879f03d4485e04b8532621f14168f6e3`. Odniesienie T3 Code 3f4e5a2 docs/user/subagents.md oraz GPUI start_child, report_to_parent i stop_children.

Test: Playwright ade/web/e2e/child-sessions.e2e.ts 1/1 w 5,2 s w /tmp/ade-622-47a0/diff17/pj49.log. Test Rust archive_rejects_the_whole_selection_while_a_child_runs w /tmp/ade-622-47a0/ownershipTests559-core.log (350 zaliczonych, 6 pominiętych, 113 poza filtrem). TypeScript tcAUTO4.log.

Wynik: Rodzic pracujący w trybie plan odmówił delegacji w szerszym ask. Prawy panel utworzył osobną sesję ACP w plan. Próba kolejnej delegacji z tej sesji oraz obie ścieżki archiwizacji rodzica zostały odrzucone. Fold ukrył podwątek, a Show 1 more przywróciło go na liście. Zatrzymanie rodzica wysłało do procesu potomnego dokładnie jedno anulowanie. Po ustaniu pracy kolejna próba uruchomiła recenzenta w plan, z poleceniem zakazującym edycji. Dziennik dziecka potwierdził wysłaną treść, a dziennik rodzica dokładnie jedno zdarzenie report z identyfikatorem recenzenta i pełną końcową odpowiedzią. W oknie pojawiła się jedna karta recenzji. Z panelu otwarto sesję recenzenta z własnym polem wiadomości. Użyto lokalnego procesu testowego ACP. Wybór zewnętrznego dostawcy i maszyny nie był częścią tej próby.
