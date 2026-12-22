# Serwery MCP w CLI i w nowych sesjach ACP

Wiersze: CMD-38
Data: 2026-12-22
Rewizja: ADE 0.1.138, Agent 0.1.142, Studio macOS ARM64. SHA-256 pliku wykonywalnego GuideApp559.app `512973e8ad080095b3ccad7681baa092a7b69be26a970549b5bae5a6bef72e9d`, CLI displaycli559 `7b20cf4ad16f116e13c483892df3746f433b65b33a837871504eee5f5fc6f9d6`.
Test: W ade/web uruchomiono `bunx playwright test e2e/cli-mcp-launch.e2e.ts e2e/serve-controls.e2e.ts e2e/serve-search-import.e2e.ts e2e/tool-settings.e2e.ts -g 'CMD-38|PKEY-16|/mcp import|every server and skill|edits keep hidden|refused change'`. W zestawie CLI sprawdzono m.in. `a_project_server_runs_only_once_approved`, `tools_of_a_stdio_server_are_offered_and_run`, `an_expiring_token_is_refreshed_and_stored` i `an_acp_client_server_runs_over_the_same_named_mcp_json_one_until_the_client_drops_it`.
Wynik: 8/8 E2E, 1023 zaliczone testy CLI (4 pominięte). Panel `/mcp` pokazał błąd startu lokalnego procesu i oczekiwanie na zgodę dla serwera projektu. Sprawdzono zatwierdzanie spacją, wyłączanie i włączanie, ponowienie połączenia, dostępność OAuth dla HTTP i obsługę odmowy przez lokalny serwer. Bez logowania do zewnętrznej usługi.

Testowy agent ACP odebrał puste `mcpServers` w pierwszym `session/new`, a po zmianie ustawień dostał wpis w dwóch kolejnych sesjach.
