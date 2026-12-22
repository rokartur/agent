# Preferencje modeli i sposób wyświetlania rozumowania

Wiersze: CHAT-86, CHAT-90

Data: 2026-12-21

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA-256 programu ADE w Keys559 to `a8045743b915621f1cd74d9bfa62de801544cec3a896893630bf4192181a75bc`, a CLI Agent `9f8f83292ebb5758f8898f7b7175cc2bdb649d34cf7099b28c8f21064d2813ff`.

Test: `bun run test src/{composer-views.test.tsx,settings-{store,sections}.test.ts,settings-page.test.tsx,internationalization.test.ts,model-preferences.test.ts,keys.test.ts,keys-rules.test.ts}`, `bun run typecheck`, Oxlint zmienionych plików oraz `bun run e2e e2e/serve-model-preferences.e2e.ts`. Studio, macOS arm64, Tauri z CEF, osobny katalog domowy, CLI w trybie serve oraz lokalny dostawca testowy HTTP.

Wynik: 173/173 testów Vitest. Kontrola typów i lint bez błędów. Testy modelu sprawdzają ukrycie tej samej opcji w innym wątku przy zachowaniu jej w sesji, która jej używa, pierwszeństwo ulubionych, kolejność i odczyt uszkodzonych preferencji.

Wcześniejsza paczka Hold559 (`d524ceb173889df08c405690104c71f74a06b39f1974801df50ba0c82ce8c975`) przeszła sprawdzenie przełączenia sposobu prezentacji poziomu rozumowania oraz obsługi menu modeli myszą. Test klawiatury wykazał, że globalny skrót pokazywania zmian przejmował ⌘D na wierszu modelu. Po poprawce globalna obsługa klawiszy przepuszcza ten skrót do wiersza. Poza listą modeli obowiązują zwykłe skróty. Na Hold559 przeszły także scenariusze `thread.e2e.ts` obejmujące wybór modelu, ponowne otwarcie programu i klawiaturę w zwiniętym menu. Próba zwiniętego menu wymagała powtórki po przekroczeniu limitu czasu zamknięcia CEF.

Na Keys559 oba scenariusze przeszły razem (2/2 w 29,0 s).

- CHAT-86. Gwiazdka przeniosła drugi model na początek i zapisała `agent serve/fixture/second` w `favorite_models`. Skrót ⌘D na tym wierszu usunął wpis. Polecenie przesunięcia w górę zmieniło kolejność niezależnie od ulubionych. Po ukryciu aktywny model pozostał zaznaczony w swojej sesji. Zniknął z listy dopiero po zmianie modelu i można go było ponownie pokazać. Szkic pozostał w polu, a kolejne żądanie otrzymał właściwy model.
- CHAT-90. Ustawienia → Wygląd zmieniają prezentację między etykietą a pięcioma słupkami. Stała nazwa dostępna przycisku i zaznaczony wiersz potwierdziły zachowanie wybranego poziomu. Po przywróceniu etykiety ponownie widoczna była ta sama wartość. Zmiana wyglądu nie wysłała żądania do modelu.
