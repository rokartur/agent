# Pytania, wyszukiwanie i serwery narzędzi

Wiersze: TOOL-20, TOOL-24, TOOL-31
Data: 2026-12-22
Rewizja: Studio macOS ARM64, FinishApp559.app SHA-256 24115863d21f3285bdb55002b12d3fa2242a976f3d97b82367fc3664f44a234d, CLI 0.1.142 SHA-256 a992bf3865912f2ba40a143a734e96fb823ab4bd92788e740555749c77fdcba8. Dodatkowy test wyszukiwania w greptest559.
Test: e2e/serve.e2e.ts z filtrem SES-01|TOOL-20 (chat559/qpreviewA559/log) oraz testy Rust w previewcli559/window.log, permissioncli559/window.log i greptest559/window.log w /tmp/ade-622-47a0 na Studio.
Wynik: 3/3 E2E, 21/21, 65/65 i 90/90 w odpowiednich zestawach Rust. Zestawy mają wspólne testy.

- TOOL-20. Testowy dostawca poprosił o wybór kilku kolorów. Opcje zachowały opis i dosłowny tekst podglądu z tagami. Do chwili odpowiedzi liczba wywołań modelu pozostała równa jeden. Dwie opcje i własny tekst wróciły w kolejności formularza. W osobnej próbie odpowiedź w terminalu zamknęła formularz i wykluczyła kolejną z okna. Zarówno -p, jak i --headless zaoferowały Read, a pominęły AskUserQuestion.
- TOOL-24. Próba grep_respects_ignore_rules_literal_tokens_case_and_context używa pliku .gitignore i trzech wariantów A.B, a-b, a.b. Sprawdza smart-case, -i, tekst dosłowny i oba jednostronne konteksty. Brak trafień zwraca komunikat „No matches found” z powodzeniem. Próby rg_rows_carry_anchors_that_replace_accepts_without_a_read i rg_files_and_count_modes_skip_anchors sprawdzają -C, edycję i tryby wyjścia.
- TOOL-31. Proces stdio wystawił echo i fail z kwalifikowanymi nazwami, wykonał udane i błędne wywołanie, po wyłączeniu lista była pusta. Próba a_project_server_runs_only_once_approved wymagała zatwierdzenia konfiguracji projektu. Testy tool_names_and_urls_take_wildcards i check_permission_asks_once_per_grant_and_a_closed_reply_denies sprawdziły regułę mcp__github__* oraz pytanie dla mcp__test__record w trybie Ask.
