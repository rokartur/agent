# fx w oknie ADE

Wiersze: AGT-21, AGT-22

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA256 podpisanego Visual559b.app/Contents/MacOS/ade-tauri to 21c498a7f2d03f3b6bc28c19add9f9e2cf6403f2491460770f5af8719626fa91.

Test: Na Studio w ade/web wykonano `bun run e2e e2e/fx-acp.e2e.ts --workers=1 --timeout=42000` i `bunx --no-install vitest run src/fx-menu.test.ts src/composer-menu-items.test.ts`. W Rust przeszedł też `providers::fx::tests::update_validates_ownership_and_major_version`.

Wynik: 3/3 E2E i 32/32 Vitest. W osobnym katalogu domowym aplikacja uruchamia atrapę CLI fx w wersjach 0.0.13 i 0.0.14. Test obejmuje grupowanie modeli, instrukcję logowania, zmianę dostawcy i modelu w sesji bez zmiany ustawień CLI, zmianę uprawnień przez wznowienie sesji, przekazanie flagi profilu MCP i zachowanie dodatkowego serwera ADE. Starszy fx odrzuca pełny dostęp, nowszy wymaga potwierdzenia. Menu dolara łączy warianty różniące się wielkością liter i zachowuje dokładną pisownię. Aktualizacja ogranicza się w teście do walidacji właściciela i przygotowania polecenia. Nie instalowano pakietów, nie łączono się z kontem ani z prawdziwym serwerem MCP. Wykluczenie fx z generowania tytułów i komunikatów commitów zweryfikowano w kodzie ade/core/src/agents/mod.rs.
