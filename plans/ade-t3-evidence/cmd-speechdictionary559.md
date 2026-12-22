# Słownik użytkownika i projektu

Wiersze: VOX-06
Data: 2026-12-22
Rewizja: ADE 0.1.138, Studio macOS ARM64, SHA-256 QuotaB559.app `413f3a7b4a6f7800b4f41fb658ad64c20ffc1552c044db88a0782e0a6e9b897e`.
Test: W ade/web uruchomiono `bunx playwright test e2e/speech-dictionary.e2e.ts e2e/voice.e2e.ts -g 'VOX-06|Voice page lists|engine, the read-aloud speed'` oraz `bunx vitest run src/{media-prefs,voice,settings-sections,internationalization}.test.ts src/{dictation,voice-settings}.test.tsx src/speech-dictionary.test.ts`.
Wynik: 3/3 E2E i 108/108 Vitest. W ustawieniach zapisano ten sam alias dla dwóch różnych haseł. Przy pierwszym dyktowaniu okno wstawiło do edytora zapis projektowy. Po usunięciu wpisu z projektu kolejne dyktowanie użyło zapisu osobistego. W teście kontrolowano tekst zwracany przez silnik, bez otwierania mikrofonu.

Testy jednostkowe objęły odrzucenie 101. pozycji, dziewiątego aliasu, duplikatów po normalizacji Unicode i zbyt długich zapisów. Z obu słowników do jednego dyktowania trafia najwyżej 100 haseł po uwzględnieniu pierwszeństwa projektu. Dane pozostają na urządzeniu. Reguły stosują się do wyników Whisper, a Apple Speech bez czyszczenia pozostawia tekst bez zmian.
