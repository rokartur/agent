# Status rozmowy i szerokość banera błędu

Wiersze: CHAT-62

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `f5febad7af1ac3274f20d61f7177f4c70f2572fd1299ec0fcf88b77048e2eccd`, programu `ec35e8f8ae199e6de19509b26356ca3decd9b5907a1441220e62cb15eff096b4`. Podpis aplikacji i archiwum przeszły kontrolę.

Test: Playwright w `ade/web/e2e/` z filtrem `CHAT-62` dla `serve-controls`, `serve-panels`, `sidebar-running` i `transcript`. Log Studio `/tmp/ade-663-ui/bar669p-check.log`. Lokalne środowisko testowe z CLI i atrapą modelu.

Wynik: Przeszły 4 testy w 45,9 s. Status celu zmieniał się po pauzie, wznowieniu i zakończeniu. Sprawdzono oczekiwanie na zgodę oraz zadania w tle. Baner błędu miał szerokość kolumny edytora i dawał się zamknąć.
