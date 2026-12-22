# Serwery MCP z plików agentów

Wiersze: INT-04

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. Usage559.app, SHA-256 dd93baa96d426c4125ec0484ea34c07e5d1a6b3ccbfc6fbe60314516a71c7924.

Test: `bun run e2e e2e/agent-mcp.e2e.ts e2e/codex-integration.e2e.ts e2e/claude-integration.e2e.ts --workers=1 --timeout=42000` i Rust `codex_uses_only_the_selected_accounts_defined_servers`.

Wynik: 6/6 E2E w 31,7 s i test Rust OK. Błędny JSON w konfiguracji Cursor wywołał komunikat w nawigacji, który otworzył Narzędzia. Po poprawieniu pliku i odświeżeniu komunikat zniknął. Przełącznik zapisał i usunął regułę disabledAgentMcpServers. Import dopisał maps do mcp.json Agent CLI bez zmiany pliku Codex. Fikcyjne procesy potwierdziły przekazanie deniedMcpServers dla Claude oraz mcp_servers.maps.enabled=false dla Codex. Nieznana serwerowi nazwa nie stała się częściową konfiguracją Codex.

Zakres: reguły dotyczą nowych lokalnych sesji Claude Code i Codex. Testy sprawdziły komunikaty protokołu, bez uruchamiania zewnętrznych usług MCP.
