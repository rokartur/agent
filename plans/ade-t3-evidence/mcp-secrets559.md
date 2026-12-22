# Poświadczenia serwerów MCP

Wiersze: INT-03, INT-05

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. Vault559.app SHA-256 300e1ba3428c5f6c0565dbcb31fe00cc076b6fd7c9024949abe0e86619caff7f, agent 6be399d3f466369d6d5f8e3ccbfa9b8228c456f112ff2b351c1c5fb32a336262.

Test: `cargo test --locked --bin agent mcp::` oraz `bun run e2e e2e/mcp-sign-in.e2e.ts e2e/tool-settings.e2e.ts e2e/tool-settings-ui.e2e.ts --workers=1 --timeout=42000` na Studio. Izolowane katalogi użytkownika, fikcyjne dane, lokalny serwer OAuth i atrapa otwierania przeglądarki.

Wynik: 32/32 CLI i 12/12 E2E. Zapis serwera zastępuje wartości nagłówków i sekret klienta OAuth referencjami. Zmiana nazwy z ukrytym nagłówkiem nie zmienia konfiguracji do czasu ponownego wpisania wartości. Klucz jest związany z projektem, nazwą, adresem i polem. Przesłonięcie serwera globalnego przez projekt blokuje odczyt. CLI rzeczywiście autoryzuje się z użyciem migrowanego sekretu oraz, w osobnej próbie, zmiennej środowiska. W obu przypadkach sekret pozostaje poza adresem autoryzacji i plikiem mcp-auth.json. Próby objęły także wznowienie czatu i jawne udostępnienie publicznego klienta agentom natywnym.

Ograniczenia: migracja następuje przy zapisie serwera. Wspólny magazyn CLI i ADE to lokalny nieszyfrowany plik ~/.agents/mcp-secrets.json (0600 na Unixie), zapisywany atomowo z blokadą. Wymaga stałego adresu serwera. Osierocone wpisy pozostają w pliku. Zewnętrzni klienci muszą obsługiwać referencje lub korzystać ze zmiennych środowiska.
