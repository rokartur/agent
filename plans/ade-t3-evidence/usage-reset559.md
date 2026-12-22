# Plan i kredyty resetu Codex oraz Claude

Wiersze: USE-07

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. CreditLayout559.app SHA-256 e36773dea4c7983230dba2a22c9617790efaa8fda7d011f93e813671295314e2.

Test: `bun run e2e e2e/usage-credits.e2e.ts --workers=1 --timeout=42000` oraz `usage_credit_codex_checks_account_and_confirmation` i `usage_credit_grants_require_live_provider_selection` w Rust. Każdy test okna uruchamia aplikację z oddzielnym katalogiem użytkownika i wyłącznie lokalnymi atrapami Codex app-server oraz curl w PATH. Testy nie korzystają z kont zewnętrznych.

Wynik: 2/2 E2E w 9,5 s i 2/2 Rust. Otwarcie Limitów nie pobiera planów. Osobno sprawdzono wymóg zgody, liczbę kredytów, szczegóły planu i okien limitów, anulowanie, zmianę konta przed potwierdzeniem oraz pojedynczy reset u każdego dostawcy. Cofnięcie uprawnienia i usunięcie dostępu usuwają token Claude z pamięci aplikacji. Bez podanych danych reset Claude jest niedostępny, również dla logowania przez pęk kluczy macOS.

Zakres: odczyt uruchamia się z osobnego wiersza konta w sekcji Plan i dostępne resety. Codex używa konta aplikacji app-server. Claude wymaga jawnego podania identyfikatora organizacji i tokenu do odczytu zużycia na czas sesji. ADE nie odczytuje plików logowania ani pęku kluczy. Testy kontraktu nie potwierdzają działania na rzeczywistych planach abonamentowych.
