# Instancja lokalnego dostawcy ACP

Wiersze: AGT-28

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, Hostnames559.app, SHA-256 ade-tauri `8e847aa13b4c07f04e13ff50b15e150821b93e36b914bc7475e45273ae88c1fe`.

Test: `bun run e2e e2e/acp-instance.e2e.ts --workers=1 --timeout=42000` (cmd559/run-p4jR/run.log, izolowane HOME i PATH), `vitest run src/providers.test.ts src/provider-detail.test.tsx`, `bun run typecheck`, Rust `instance_environment_is_scoped_and_never_lists_stored_values` (routeTests559.log).

Wynik: 1/1 E2E, 39/39 Vitest, TypeScript bez błędów, wskazany test Rust przeszedł. Po dodaniu lokalnej instancji ACP test w trakcie tury odrzucił zwykły tekst w polu klucza, ustawił zmienną, nazwę, kolor i dosłowne argumenty. Nadpisanie projektowe zablokowało nową sesję. Trwająca tura zakończyła się prawidłowo. Włączenie w projekcie przy globalnym wyłączeniu pozwoliło uruchomić nowy proces, który odebrał zmienną i argument ze spacją. Usunięcie działa po stałym identyfikatorze mimo zmiany etykiety.

Zakres: próbny lokalny proces ACP bez rzeczywistych kont. Nadpisanie dostępności dotyczy lokalnej komendy ACP. Osobne instancje wymagają odrębnych poleceń początkowych, np. różnych argumentów profilu. Zmiana nazwy wyświetlanej zachowuje tożsamość istniejących rozmów.
