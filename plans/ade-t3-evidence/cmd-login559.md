# Logowanie i anulowanie dodawania konta

Wiersze: CMD-50
Data: 2026-12-22
Rewizja: ADE 0.1.138, Agent 0.1.142, Studio macOS ARM64. SHA-256 pliku wykonywalnego GuideApp559.app `512973e8ad080095b3ccad7681baa092a7b69be26a970549b5bae5a6bef72e9d`, CLI displaycli559 `7b20cf4ad16f116e13c483892df3746f433b65b33a837871504eee5f5fc6f9d6`.
Test: W ade/web uruchomiono `ADE_TEST_BUN=$(command -v bun) bunx playwright test e2e/serve-device-accounts.e2e.ts e2e/provider-setup.e2e.ts e2e/serve-controls.e2e.ts -g "AGT-01|AGT-06|PLG-05|CHAT-62"`. Test CLI `api::accounts::tests::file_round_trips_with_owner_only_access` sprawdza uprawnienia zapisu.
Wynik: 4/4 E2E, z czego 3 dotyczą kont, i 1023 zaliczone testy CLI (4 pominięte). Test z prawdziwą wtyczką UsageFleet i lokalnym serwerem potwierdził, że Escape w `/login` nie zmienił pliku kont i nie wysłał wpisanego tokenu. Zapisane konto w `.agents/accounts.json` ma tryb 0600. Sprawdzono potwierdzenie podmiany i zmianę tokenu. Testowe procesy Codex i Claude w ustawieniach dostawców sprawdziły przekazanie logowania przeglądarką, przez kod urządzenia i kluczem przez stdin oraz powrót po odmowie. Bez zewnętrznego logowania do subskrypcji.
