# Ustawienia, wygląd i tryb transmisji

Wiersze: CFG-01, CFG-02, CFG-03, CFG-07, CFG-08, CFG-09, CFG-12, CFG-14, CFG-15, CFG-17, CFG-19, CFG-20, CFG-21

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. Wzorzec T3 Code `3f4e5a218213c8885d9fe10f2c4478829385e5fc`.

Test: Playwright na spakowanej aplikacji z osobnym HOME dla każdego scenariusza. Test transmisji użył lokalnego serwera modelu i testowego schowka. Logi leżą w `/tmp/ade-663-ui` na Studio.

Wynik: Wszystkie 12 prób w cfg683motion-check.log przeszło. W cfg683motion-themes.log przeszło 36 z 37 prób. Osobno sprawdzono wariant bez prywatnych ikon w cfg683final-check.log. W tym wariancie po zmianie języka jedna próba zamknięcia ustawień drugim Escape zakończyła się niepowodzeniem. Po oczekiwaniu na stan pola wyszukiwania trzy powtórzenia przeszły w cfg683-language.log.

SHA-256 paczki z Iconly `810909e18ca548eaed72c7b23a16b3af5c1e2db71f57be6d4ea49efc90cd5f61`, programu `c194e9a242869e8af42f3fba07b6819ee9a6026f95c5974e464ef95dde6b4b32`. SHA-256 paczki bez Iconly `7c0055ba6a2ff1cb0338e3c10b94629673630c665322419c8675303364cf90f8`, programu `1588fd9ededc97e8f607c21b2e9060f0b555be219023d7a5e7d02dbcbb5d44cd`. Sprawdzenie podpisów i integralności archiwów ZIP przeszło dla obu wariantów.

## Nawigacja i dane

[Próby w oknie ustawień](../../ade/web/e2e/settings.e2e.ts) noszą numery kryteriów.

- CFG-01. Przejście klawiaturą przez sekcje, odczyt pól ze schematu i zwinięcie nawigacji przy szerokości 700 px.
- CFG-02. Po otwarciu Threads klawisz / i Cmd+F kierują do wyszukiwarki ustawień. Wyszukanie „buffered” otwiera Advanced i wyróżnia właściwy wiersz. Pierwsze Escape czyści wpis, kolejne zamyka ustawienia. Przed poprawką Cmd+F przejmowała rozmowa.
- CFG-03. Ścieżki beta, integrations i storage otwierają Labs, Browser i Diagnostics. Nieznana ścieżka prowadzi do General. Z licencji da się wrócić do About i do niezmienionego szkicu.
- CFG-07. [Próba migracji](../../ade/web/e2e/migration.e2e.ts) „settings mask environment values” sprawdza maskowanie, błąd edycji i zawartość pliku po błędzie oraz zachowanie rozszerzonego wpisu MCP.
- CFG-08. Lista obejmuje 11 języków i tryb systemowy. Po przełączeniu na polski wyszukiwarka rozpoznaje „język” i „language”. Test porównuje identyfikator rozmowy i treść szkicu. Kod xx-future pozostaje zapisany po przeładowaniu.
- CFG-09. Format czasu pokazuje 15:15 albo 3:15 PM, reset przywraca ustawienie systemowe. Symulowana zmiana navigator.languages i zdarzenie languagechange zmieniają język ustawień oraz odczyt menu z desktop_state z File na Plik i z powrotem. Tłumaczenia pochodzą z katalogu desktop T3 Code.

## Wygląd

[Próby wyglądu](../../ade/web/e2e/appearance.e2e.ts) odczytują style i atrybuty okna oraz zapisane ustawienia.

- CFG-12. W grupie color scheme and themes sprawdzono niezależny wybór motywów, tryb systemowy i restart. Osobna próba CFG-12 wybiera Ember w trybie Dark przy jasnym systemie. Grupa custom CSS sprawdza oba skróty zmiany wyglądu.
- Próba ograniczenia ruchu wykazała, że podgląd panelu wciąż wysyłał zdarzenia przejścia. [Poprawkę CFG-13 sprawdzono na kolejnej paczce](sidebar-666.md).
- CFG-14. Wyszukanie Composer font kieruje do prompt-font i włącza Separate fonts. Po restarcie sprawdzono cztery rodziny czcionek, rozmiar terminala oraz wygładzanie macOS. Grupa typography obejmuje też podgląd, cofanie i reset.
- CFG-15. Import i eksport, edytor, inspektor oraz otwarcie skrótem Cmd+Alt+Shift+T. Próby objęły T3, VS Code i Ghostty, w tym korektę kontrastu tekstu i komunikat WCAG AA.
- CFG-17. Próby custom CSS i „a theme with every way to fetch” sprawdzają własne style, blokowanie zewnętrznych zasobów oraz wyłączenie CSS skrótem Cmd+Alt+A.
- CFG-19. [Testy ikon](../../ade/web/src/icons.test.ts) wykonano z prywatnym submodułem i bez niego. W drugim wariancie porównanie zasobów webowych z 120 prywatnymi plikami SVG wykazało zero zgodnych plików i zero zgodnych adresów data URL. Logi cfg683-icons-check.log i cfg683-lucide3.log.

## Labs

- CFG-20. Go back wraca do General bez zgody. Po zgodzie otwiera się wiersz broadcast-mode. Po restarcie nie ma drugiego pytania.
- CFG-21. [Test z Agent CLI](../../ade/web/e2e/serve-information.e2e.ts) sprawdza zakresy maski dla fikcyjnego adresu e-mail, IP i klucza przed przeładowaniem okna i po nim. Serwer modelu i /copy dostają oryginał. Przed zmianą po przeładowaniu brakowało wszystkich trzech zakresów.
