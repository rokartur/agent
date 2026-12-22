# Pływający podgląd strony agenta

Wiersze: WEB-12

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA-256 programu Float559.app 4ff368a80bb95a5d6c74f851b89a5e2bb192fdceeb6b010268450b82079bedf6. Domyślna wartość true pochodzi z packages/contracts/src/settings.ts w T3 Code 3f4e5a2.

Test: bun run e2e e2e/serve-events.e2e.ts e2e/browser.e2e.ts -g 'WEB-12|WEB-09|a picked element'. Dziennik /tmp/ade-622-47a0/chat559/floatA559/log na Studio. CLI 0.1.142, testowy model zwracający Page, odizolowany katalog domowy, serwer na interfejsie lokalnym.

Wynik: 4/4 w 27 s. Formularz pojawił się nad rozmową. Zmiana strony okna, powiększenie i powrót zachowały wprowadzony tekst. Odpowiedź dotarła do procesu CLI. Sprawdzono zamknięcie podglądu. Po wyłączeniu przełącznika na tym urządzeniu formularz otworzył się w panelu i również przyjął odpowiedź. Po dodaniu tłumaczeń przeszło 2753/2753 testów Vitest, TypeScript i oxlint (floatWebC559.log).

Podgląd działa wewnątrz okna aplikacji dla Page. Próba nie obejmuje zdalnego strumienia Chromium (WEB-01) ani narzędzi sterowania stroną (WEB-11).
