# Serwery MCP w ustawieniach i na starcie sesji

Wiersze: INT-01, INT-02

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, macOS ARM64, Naming559.app, SHA-256 `3548fac0e59618d0a39c5341ce8434b206b49e686b46d4f4fe7965e5b3f110dc`.

Test: Playwright na Studio, cli-mcp-launch.e2e.ts, tool-settings.e2e.ts oraz tool-settings-ui.e2e.ts. Test rdzenia resolves_only_values_and_rejects_partial_servers. W CLI cargo test --locked --bin agent na kopii mcpEnv559.

Wynik: 7/7 w oknie w `/tmp/ade-622-47a0/chat559/integrationsD559/log`. Dla stdio i HTTP dodanie, edycja, wyłączenie, ponowne włączenie i usunięcie działały oddzielnie w pliku globalnym i projektowym. Oba formularze odrzuciły nazwy zastrzeżone. Ponowienie po poprawce nazwy dostępności przycisku sugestii przeszło także kontrolę axe.

Dwie kolejne sesje ACP otrzymały rozwinięte wartości `${NAME}`, `${env:NAME}` i `${NAME:-default}`. Obie ominęły serwer wymagający brakującej zmiennej. W logu były dwa ostrzeżenia, po jednym na sesję. Szablony pozostają w ustawieniach. Uruchomienie z Findera ładuje zmienne przez login_env, a kontrolowany proces w teście otrzymał je bezpośrednio. W serwerach tworzonych przez aplikację nie podstawia się wartości ponownie.

Test rdzenia przeszedł w mcptest559-core.log. Testy CLI w mcpEnv559/window.log to 1025 zaliczonych, 4 pominięte. Użyto lokalnych procesów i danych testowych.
