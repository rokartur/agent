# Zarządzane środowisko Antigravity

Wiersze: AGT-10

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, QuotaB559.app, SHA-256 ade-tauri `413f3a7b4a6f7800b4f41fb658ad64c20ffc1552c044db88a0782e0a6e9b897e`.

Test: `bun run e2e e2e/antigravity-runtime.e2e.ts --workers=1 --timeout=29000`, `bun run typecheck`, `bun run test src/provider-detail.test.tsx src/providers.test.ts` i moduł Rust `providers::antigravity::tests` na Studio.

Wynik: 1/1 E2E i 39/39 testów interfejsu. E2E odrzuciło operacje bez potwierdzenia, sprawdziło blokadę usuwania przed wyłączeniem dostawcy i anulowanie obu operacji. Po potwierdzeniu usunięcia wspólnego środowiska historia rozmowy oraz oddzielny profil zostały zachowane. Testy Rust sprawdziły źródło manifestu, wersję, platformę, SHA-512, odmowę instalacji archiwum zawierającego dowiązanie lub wiele plików i ochronę obcych plików podczas usuwania.

Zakres: instalacja zarządzana, z pierwszeństwem lokalnego `agy` w PATH. Użyto tymczasowego profilu, lokalnego archiwum i symulatora CLI. Bez pobierania lub uruchamiania rzeczywistych instalatorów i bez kont użytkowników.

Pełną instalację prawdziwego środowiska dla AGT-10 sprawdza późniejszy przebieg: `plans/ade-t3-evidence/antigravity-w1.md`.
