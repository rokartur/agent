# Układ wiersza w panelu sesji

Wiersze: BAR-65

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. CreditLayout559.app, SHA-256 pliku wykonywalnego e36773dea4c7983230dba2a22c9617790efaa8fda7d011f93e813671295314e2.

Test: `bun run e2e e2e/external-mcp.e2e.ts e2e/sidebar-groups.e2e.ts -g 'BAR-11|BAR-50|BAR-65|the endpoint is there|an app signs in|the wizard hands|an app that may operate'`. Rust `later_device_edits_win_and_stay_private`, Vitest `sidebar-layout.test.ts`.

Wynik: 7/7 E2E, 1205/1205 testów Tauri i 2749/2749 Vitest. W odizolowanym katalogu sparowany klient MCP próbował ukryć tytuł, co aplikacja odrzuciła. Potem wywołanie t3_theme_set przeniosło tytuł do pierwszego wiersza. Ręczne przeniesienie do ostatniego w ustawieniach wyglądu przetrwało przeładowanie. Odczyt t3_theme_read zwrócił poprzedni układ agenta. Test modelu zachował nieznane elementy, linie i warianty, a test Rust ponownie otworzył magazyn po edycji.

Zakres: nazwa środkowej linii w zapisie T3 to middle. Edytor obsługuje też wcześniejsze mapowanie elementów na linie. Narzędzia ADE są widoczne jako agent_theme_read i agent_theme_set, z aliasami T3. Ten test dotyczy wierszy w oknie ADE. Publikowanie pełnych motywów to osobna pozycja CFG-18.
