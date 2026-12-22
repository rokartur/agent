# Bramka narzędzi MCP w Labs

Wiersze: INT-06

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. Gateway559.app, SHA-256 b8b3a8e9a9feb6674ef0b026bb73197afb4acf779a97797fad7baa2154fd8ba9. Agent CLI, SHA-256 e94cbe34ce9c91a95102eb383bd35d59ac320cafc822354c3f11f7d8450c3234.

Test: `bun run e2e e2e/mcp-gateway.e2e.ts --workers=1 --timeout=42000` i `cargo clippy --locked --bin agent -- -D warnings`. Izolowane HOME i uznany za zaufany katalog testowy, fikcyjna odpowiedź logowania, lokalny serwer HTTP, proces Agent CLI, symulowane odbiorniki konfiguracji Codex i Gemini.

Wynik: E2E 1/1 w 5,2 s, Clippy OK. Pierwsze otwarcie sesji bez bramki nie zawierało konfiguracji. Włączenie Labs wymagało osobnej zgody na serwer. Nieaktualny adres został odrzucony. Nowe połączenia Codex i Gemini dostały polecenie stdio bez danych logowania. Agent CLI wykonał uzgodnienie protokołu, pobrał listę i wywołał narzędzie z uwierzytelnieniem HTTP. Wyłączenie bramki zatrzymało następne wywołanie działającego procesu i usunęło konfigurację z kolejnej sesji.

Zakres: lokalne, standardowe polecenia agentów w zaufanych projektach i zalogowane serwery globalne HTTPS lub HTTP na 127.0.0.1 bez niestandardowych nagłówków. Bramka obsługuje narzędzia. Nie przekazuje zasobów ani szablonów promptów. Logowanie odbywa się w Narzędziach. Otwarty agent dostaje nową konfigurację przy ponownym uruchomieniu.
