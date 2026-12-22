# Mostek MCP i narzędzia dostępne dla zewnętrznych klientów

Wiersz: EXT-05

Data: 2026-12-22

Rewizja: Studio, macOS ARM64. Generators559.app SHA-256 `1cf0cf593aa6d642ce436c2043d7fe2200890adef0bc82cfb50049b5aa242572`, agent 0.1.142 SHA-256 `322323b8dfc4f7aed813e9876be3e3936574c7a7a4201e4da19216489118732c`.

Test: `bun run e2e e2e/external-mcp.e2e.ts`, dodatkowo filtr `-g 'the wizard'` po rozszerzeniu asercji. Studio, katalog `/tmp/ade-622-47a0`, dzienniki `chat559/mcpGen559/log`, `chat559/mcpScopeB559/log`, `genTests559.log`.

Wynik: 4/4 w 27,1 s i rozszerzony test 1/1 w 6,9 s. Sesja OAuth wymagała decyzji w oknie. Przez stdio sprawdzono odroczone wyliczenie narzędzi i wywołanie przez tool_call, a przez acp-mcp-call bezpośrednią listę wątków i odmowę po odwołaniu zgody. Prywatny wątek nie pojawił się w odpowiedziach. Z prawami odczytu i obsługi sesji lista i wyszukiwanie nie ujawniły narzędzi delegowania, sekretów, renderowania HTML, podglądu ani urządzeń. Próba ich wywołania przez pośrednika zwróciła kod JSON-RPC -32602. Testy Rust objęły walidację adresu oraz zgodność zakresów. Użyto tymczasowego klienta i lokalnego adresu testowego.
