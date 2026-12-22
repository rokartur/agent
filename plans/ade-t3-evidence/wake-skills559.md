# Wybudzenia sesji i nazwy umiejętności

Wiersze: TOOL-18, TOOL-21
Data: 2026-12-22
Rewizja: Studio macOS ARM64, roboczy Agent 0.1.142 c787b84554db1370747108ea280d44dc857cc00a54cb8f53a79d4ba8383d1127, Switch559.app e2b7b2c6ea56fc2e3779334e502b10e33b8e82b23822be73fbc8d103d2125bbb.
Test: cargo test -j 2 --locked --bin agent -- --test-threads=4, bun run e2e e2e/serve-events.e2e.ts -g 'TOOL-21|TOOL-18', bun run e2e e2e/forge-watch.e2e.ts -g 'a failing check'. Logi Studio w /tmp/ade-622-47a0/wake559/window.log, chat559/wakeOne559/log i chat559/wakeForge559/log.
Wynik: 1026 zaliczonych, 4 pominięte w CLI. 2/2 w oknie z agent serve i kontrolowanym modelem. 1/1 w oknie GrokWindow559.app z kontrolowanym stanem PR.

Po ScheduleWakeup z opóźnieniem dwóch sekund model otrzymał dokładnie dwa żądania łącznie z początkowym. Drugie zawierało zaplanowaną treść. W rozmowie pokazano identyfikator cr-1 i opis. Test wakeup_queues_its_prompt_once_and_delete_cancels sprawdził anulowanie przez CronDelete. W grokTestsD559-core.log test a_watch_passes_on_each_check_result_once_per_head_and_reviews_after_it_began sprawdził Wake. W grokTestsD559.log a_watch_wakes_once_for_each_change_and_ends_on_merge sprawdził obserwację PR, w oknie potwierdzono pojedynczą reakcję na awarię CI i skuteczne zatrzymanie obserwacji.

Skill odczytał różne instrukcje dla ledger:check z wtyczki oraz billing:check z folderu i wstawił argument June. Nazwa spoza listy i komenda help zwróciły błąd. Test skill_tool_only_expands_listed_scoped_and_enabled_plugin_skills sprawdził też wyłączenie wtyczki, zakaz użycia przez model, próbę podania ścieżki i cykliczny link katalogu.
