# Motywy z Open VSX

Wiersze: CFG-16
Data: 2026-12-22
Rewizja: Studio macOS ARM64, Market559.app, SHA-256 ade-tauri 09682d86c27fb5188068496f66e3d9e78098849cb59626ae1b301c63c755e945. Odniesienie T3 Code 3f4e5a2, packages/shared/src/openVsxThemes.ts.
Test: ADE_E2E_OPEN_VSX=1 bun run e2e e2e/appearance.e2e.ts -g 'CFG-16|a file that could fetch'. Dzienniki Studio /tmp/ade-622-47a0/chat559/vsxA559/log oraz vsxWebB559.log.
Wynik: 2/2 w oknie i 2731/2731 Vitest, w tym 6/6 testów importera. TypeScript i oxlint bez błędów.

Wyszukiwanie w publicznym rejestrze wymaga podania frazy i zatwierdzenia. W próbie z rejestrem pobrano kolekcję Catppuccin for VSCode, sprawdzono obecność Mocha, po ponownym uruchomieniu okna także Latte. Test odrzucenia pliku z niedozwolonym kolorem nie pozostawił zapisanego motywu.

Testy lokalne objęły komunikat o braku motywu kolorów, dziedziczenie plików JSONC, zakaz CSS z rozszerzenia, cykle, ścieżki poza pakietem, błędną sumę SHA-256 i obce źródło sumy. W oknie zezwolono na pobieranie z API open-vsx.org i serwera plików openvsx.eclipsecontent.org. Odczyt archiwum działa w pamięci, bez instalowania wykonywalnych części rozszerzenia. Użytkownik może wybrać kolekcje z obsługiwanymi licencjami.
