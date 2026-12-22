# Ukrywanie umiejętności u dostawcy

Wiersze: INT-07

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi, macOS ARM64 na Studio. SkillGate559.app, SHA-256 `f4de34ede5bce3dcf326efbcfc2613493e56c15bdab2437a6b5be846405a03dd`.

Test: Playwright, tool-settings-ui.e2e.ts, claude-integration.e2e.ts i codex-integration.e2e.ts. Testy Rust tool_settings::provider_skills w deviceTests559.log. Kontrolowane procesy odpowiadały przez stdio bez kont produkcyjnych.

Wynik: 8/8 w `/tmp/ade-622-47a0/chat559/skillF559/log`. W ustawieniach ukryto umiejętność na urządzeniu, przywrócono ją w projekcie, a następnie sprawdzono wymuszenie ukrycia i powrót do dziedziczenia. Agent bez obsługi tych reguł otrzymał informację o ograniczeniu. Kontrola axe przeszła. Weryfikacja obejmuje przekazywane opcje, nie zachowanie zewnętrznych usług po ich odebraniu.

Claude otrzymał skillOverrides razem z ustawieniem kompakcji. Codex otrzymał skills.config w thread/resume z wymogiem odczytu. OpenCode otrzymał OPENCODE_PERMISSION z lokalnym wyjątkiem i zachowaną odmową Bash. Polityka urządzenia ma pierwszeństwo, a nazwy z symbolami wieloznacznymi są odrzucane. Zmiany dotyczą kolejnych uruchomień. Widoczność w menu edytora pozostaje niezależna.
