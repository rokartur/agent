# Konfiguracja agentów

Wiersze: WIN-35

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `f5febad7af1ac3274f20d61f7177f4c70f2572fd1299ec0fcf88b77048e2eccd`, programu `ec35e8f8ae199e6de19509b26356ca3decd9b5907a1441220e62cb15eff096b4`. Podpis aplikacji i archiwum przeszły kontrolę.

Test: Playwright w `ade/web/e2e/onboarding.e2e.ts`, filtr `WIN-35`. Logi Studio `/tmp/ade-663-ui/win665-all{1,2}.log`. Dwa lokalne instalatory testowe, bez instalowania dostawców.

Wynik: Przed poprawką instalatory pracowały równocześnie. Po poprawce test przeszedł w 5,8 s. Codex wystartował po błędzie instalatora Claude. Start without an agent otworzyło aplikację bez tworzenia sesji.
