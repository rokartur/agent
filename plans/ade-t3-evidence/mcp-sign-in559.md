# Logowanie do serwerów MCP

Wiersze: INT-05 (częściowo)

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. FolderDrop559.app, SHA-256 2cb5cb80febcb4d6254a3d7f8e2f414fe145c10e3e651bc4faae79f50094b3b0. Agent CLI, SHA-256 e94cbe34ce9c91a95102eb383bd35d59ac320cafc822354c3f11f7d8450c3234.

Test: `bun run e2e e2e/mcp-sign-in.e2e.ts --workers=1 --timeout=42000` i `cargo test --locked --bin agent oauth`. Proces Agent CLI użył fikcyjnego klienta i lokalnego serwera HTTP OAuth, z atrapą otwierania przeglądarki. Bez zewnętrznych usług i prawdziwych kont.

Wynik: E2E 3/3 w 16,9 s i Rust 20/20. Potwierdzono odłożenie logowania, powrót do konfiguracji, zapis odwołania do zmiennej środowiskowej, PKCE, dokończenie przez adres przekierowania, odrzucenie złego stanu lub adresu i wylogowanie. Wartość sekretu klienta nie pojawiła się w magazynie logowania i widoku narzędzi. Po osobnej zgodzie publiczny identyfikator klienta trafił do lokalnych zaufanych sesji Claude Code i Codex, z pominięciem Gemini, niezaufanego katalogu i serwera po zmianie adresu.

Ograniczenia: logowanie z ustawień dotyczy globalnych serwerów o jawnych adresach, a nie serwerów pochodzących z repozytorium. Klient poufny wymaga zgodnego źródła punktu wymiany. W tym przebiegu korzystał ze zmiennej środowiskowej. [Późniejszy test magazynu poświadczeń](mcp-secrets559.md) potwierdził też logowanie tym samym klientem po migracji sekretu do lokalnego magazynu. Adaptery natywne otrzymują wyłącznie publiczne identyfikatory, bez sekretów. Karta logowania w zaufanej rozmowie Agent CLI pokazała tylko globalny serwer z OAuth, pominęła serwer z repozytorium i zachowała odrzucenie po przeładowaniu. Testy adapterów potwierdzają treść komunikacji, bez logowania u zewnętrznych dostawców.
