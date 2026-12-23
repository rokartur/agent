# Oddzielne połączenie z ChatGPT w Codex

Wiersze: AGT-04 (częściowo)

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. CodexHome559.app, SHA-256 d16cf71c9e7882274891d3636890196b8e9ef3c87ae84f562b7fb115a2709817.

Test: `bun run e2e e2e/codex-chatgpt.e2e.ts --workers=1 --timeout=42000`, `vitest run src/provider*.test*` i Rust `connecting_does_not_change_the_active_cli_or_share_a_home`. Izolowane HOME i PATH oraz lokalny proces symulujący protokół Codex i logowanie urządzenia. Bez rzeczywistych kont.

Wynik: E2E 1/1 w 8,3 s, Vitest 41/41, Rust OK. Brak potwierdzenia ChatGPT i anulowanie terminala pozostawiły profil CLI bez zmian. Udane logowanie uruchomiło sesję w osobnym katalogu. Połączenie ChatGPT pokazało Manage usage, ukryło logowanie kluczem i pominęło pobieranie limitów. Nowa sesja odmówiła wyboru Fast i Ultrafast. Po użyciu Use existing CLI kolejna sesja dopuściła oba tryby, a aplikacja odczytała limity z dotychczasowego CLI.

Ograniczenia: ADE wymaga lokalnej instalacji Codex i stosuje logowanie urządzenia. Brak dostarczanego z aplikacją środowiska Codex oraz ręcznego przekierowania OAuth dla logowania zdalnego. Zmiana dotyczy nowych połączeń. Test nie otwierał witryny rozliczeń ani nie weryfikował logowania z usługą zewnętrzną.

Pozostałą część AGT-04, czyli ukryte paski i odnośnik „Manage usage” poza stroną dostawcy, sprawdza późniejszy przebieg: `plans/ade-t3-evidence/codex-chatgpt-w1.md`.
