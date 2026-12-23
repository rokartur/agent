# Antigravity i wybór konta

Wiersze: AGT-11

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, Sweep559.app, SHA-256 binarnego ade-tauri `b4132670e6a9c10daa260a6c597c1478682c75c443069a89416df9bc817d3924`.

Test: `bun run e2e e2e/antigravity-auth.e2e.ts e2e/antigravity-runtime.e2e.ts --workers=1 --timeout=42000`, testy Rust `providers::antigravity_auth::tests`, kontrola typów i lint nowych plików. Każdy test okna uruchamia lokalny zastępnik agy w osobnym katalogu domowym.

Wynik: 3/3 E2E, w tym 2/2 przypadki AGT-11, 2/2 testy Rust modułu. Aplikacja przekazała odpowiednie metody ACP dla Google, Gemini Enterprise i Vertex ADC, bez przejęcia kluczy i projektu z otoczenia. Trzy osobne katalogi profili zachowały własne ustawienia GCP. Potwierdzono odrzucenie niepełnej pary projekt/lokalizacja oraz brakujących odwołań do kluczy Gemini i Vertex. Test Rust potwierdził przyjęcie odwołań do Keychain i 1Password. W oknie terminala logowania wprowadzono fikcyjny kod i po zakończeniu polecenia zapisano konfigurację Enterprise.

Zakres: bez połączenia z Google, rzeczywistych kodów i odczytu sekretów. Próba dotyczy wyboru metody i komunikacji z CLI. Nie dowodzi zalogowania do usługi Google ani rzeczywistej izolacji kont przez wszystkie wersje agy.

Logowanie kluczem i konta Google dla AGT-11 sprawdza późniejszy przebieg: `plans/ade-t3-evidence/antigravity-w1.md`.
