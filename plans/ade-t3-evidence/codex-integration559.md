# Codex w oknie sesji

Wiersze: AGT-05

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, AutomationApp559.app, SHA-256 ade-tauri `53644ba8cef2e2db1c7010490d30733d9a1532091000834b8753c011c029c69e`.

Test: `bun run e2e e2e/codex-integration.e2e.ts --workers=1 --timeout=29000`, testy Rust w `ade/core/src/agents/codex/integration.rs`. Lokalny symulator protokołu app-server z własnym katalogiem domowym i istniejącym wątkiem. Bez konta i bez przesyłania danych poza Studio.

Wynik: 1/1 E2E. Wznowienie w polityce wykluczającej pełny dostęp przekazało do app-server `read-only` oraz `on-request`. Wybór zgody dla aplikacji Calendar tylko na sesję zwrócił oczekiwany zakres, a osadzony obraz PNG pojawił się w wątku. Anulowanie /feedback i wywołanie bez zgody niczego nie wysłały. Po potwierdzeniu symulator dostał jeden raport i odesłał widoczne w oknie potwierdzenie. Liczba wywołań turn/start pozostała równa jeden. Testy Rust sprawdzają też odrzucenie niedozwolonego zakresu zgody i obsługę obrazu bez osadzonych danych.
