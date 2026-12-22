# Sterowanie celem w oknie

Wiersze: CMD-47
Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, macOS, podpisana Recover559.app (SHA-256 3e3b6f742fecfc02ad8663ab98bf33e5dd7274e7cef202ecfb5031401f9b6205) i CLI displaycli559 (7b20cf4ad16f116e13c483892df3746f433b65b33a837871504eee5f5fc6f9d6). Tymczasowe katalogi domowe. Playwright na CEF z lokalnymi procesami testowymi odpowiadającymi przez stdio. Nie używano płatnych kont.

Test: 8/8 w e2e/provider-goals.e2e.ts i e2e/serve-controls.e2e.ts z filtrem CMD-47|CHAT-62|/goal accepts. Codex sprawdza obsługę przed przerwaniem pracy, wstrzymuje cel do rozpoczęcia tury, następnie go aktywuje. Przetestowano status, pauzę, wznowienie, usunięcie, zachowanie celu po anulowaniu, odmowę przy braku celu, blokadę niepoprawnego żądania i brak przerwania obcej tury podczas usuwania. Alt+Enter zachowuje polecenie w kolejce. Serwer bez obsługi zachowuje szkic i turę.
- Claude Agent ACP, OpenCode i Antigravity otrzymały kolejno cel, pauzę, wznowienie i wyczyszczenie. Sprawdzono rzeczywiste parametry session/prompt i liczbę session/cancel. Dwa testy zarządzanej sesji CLI potwierdziły dotychczasowe sterowanie także podczas pracy.
Wynik: 92/92 Vitest, w tym wykrywanie możliwości i progu OpenCode 2.2.5. Rust zaliczył validates_goal_length_before_changing_a_goal i only_local_workspace_windows_can_call_the_registered_commands.
