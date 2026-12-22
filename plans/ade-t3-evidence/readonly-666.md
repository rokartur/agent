# Lista rozmów na urządzeniu z dostępem do odczytu

Wiersze: BAR-52

Data: 2026-12-21

Rewizja: ADE 0.1.138, lokalny katalog roboczy na macOS, `bun run build` w `ade/web`. SHA-256 `dist/assets/mobile-app-D6qVjpmi.js` to `07da695eee7830d63a9213332b1cbe61d76cdd047f84e1bc4f3dc75ef56f12f3`.

Test: Playwright `bun run e2e:mobile -g BAR-52` w Chromium headless 1260 z emulacją Pixel 7 i lokalną atrapą hosta. Log `/tmp/ade-666mob-test2.log`. Testy modelu menu komputera w `src/sidebar-model.test.ts` obejmują blokadę zmian i zachowanie nawigacji.

Wynik: Próba na urządzeniu sparowanym z zakresem odczytu przeszła w 2,5 s. Zablokowane były tworzenie rozmowy, zmiana nazwy, oznaczenie przeczytania, archiwizacja i terminal. Kopiowanie zapisało w schowku odsyłacz do właściwej sesji. Open pokazało odpowiedź. Host nie otrzymał żadnego wywołania zablokowanych operacji.
