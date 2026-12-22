# Limity z CLIProxyAPI

Wiersze: USE-08

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. UsageProxy559.app SHA-256 bd7abdfd5b415ae77226cce98a45e1f86302e69b4c5de0ace887e8ed25856525.

Test: `bun run e2e e2e/usage-hub.e2e.ts --workers=1 --timeout=42000` oraz testy Rust `hub_endpoints_and_credit_ids_are_stable`, `reads_only_valid_hub_windows`. Odizolowany katalog użytkownika, lokalna atrapa kontraktu CLIProxyAPI. Bez logowania i wydawania prawdziwych kredytów.

Wynik: 1/1 E2E w 7,2 s i 2/2 Rust. Formularz Add hub normalizuje adres panelu, zwraca notices po odrzuceniu klucza i umożliwia poprawę klucza bez zapisania go na dysku. Sprawdzono okna Codex, Claude i Grok, ukrycie wyłączonego konta, pominięcie wygasłych i wykorzystanych kredytów, plan, anulowanie, odrzucenie zmienionego kredytu, pojedynczy reset Codex ze stałym identyfikatorem ponowienia, reset cooldownu, odświeżenie limitów i usunięcie źródła.

Ograniczenia: konfiguracja dotyczy bieżącego urządzenia. Po zamknięciu aplikacji trzeba ponownie podać klucz zarządzania. Testy nie potwierdzają konfiguracji zewnętrznych usług.
