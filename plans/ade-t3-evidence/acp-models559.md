# Modele dostawców i przełączanie po wyczerpaniu limitu

Wiersze: AGT-29

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, Imports559.app, SHA-256 ade-tauri `c0179f778d135216569538d749fc592552a82a7e4057d8229ac712408b353609`.

Test: `bun run e2e e2e/acp-models.e2e.ts --workers=1 --timeout=42000` (cmd559/run-U061/run.log), `vitest run src/providers.test.ts`, `bun run typecheck`, Rust `native_identifiers_survive_renaming_and_a_removed_backup_uses_the_default` (peersTests559.log).

Wynik: 1/1 E2E, 20/20 Vitest, TypeScript bez błędów, wskazany test Rust przeszedł. W oknie ustawiono domyślny model wbudowany, jego nową nazwę, model własny i zapasowy. Próba ACP potwierdziła przed wysyłką oryginalny identyfikator modelu. Po zasymulowanym wyczerpaniu limitu test sprawdził brak sugestii przy wyłączonej obsłudze, odmowę dla nieaktualnego wskazania oraz zmianę modelu w trybie automatycznym. Następny prompt trafił do zapasowego modelu. Po usunięciu modelu własnego ustawienia i ręczne przełączenie wróciły do modelu domyślnego.

Zakres: izolowane HOME i PATH, lokalny próbny adapter ACP. Zmiana modelu wymaga potwierdzenia przez adapter i nie zmienia konta. Próba nie zużywała limitów prawdziwych dostawców.
