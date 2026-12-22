# Układ okna, linie sesji i tytuł rozmowy

Wiersze: WIN-44, WIN-48, WIN-63, WIN-64, WIN-67, WIN-104
Data: 2026-12-21
Rewizja: Studio, macOS ARM64, ADE 0.1.138. Baza testów 47a0e73e z rozszerzonymi scenariuszami. T3 Code 0.1.18-nightly.20261220.6517, 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
Test: `ade/web/e2e/window.e2e.ts` i `ade/web/e2e/thread.e2e.ts`, Playwright przez CDP w paczce CEF, osobny HOME dla każdej próby.
Wynik: W pierwszym przebiegu na Studio przeszło 5/5 prób z filtrem `WIN-56|thread title|a layout the gpui`. Plik `/tmp/ade-622-47a0/lane622/initial.log`. SHA-256 programu Browser640.app wynosi `f527f9a47446e4956628e48e18225e94418f7150342bdd750d85a50a6d96cdbc`.

## WIN-67

Kliknięcie tytułu otwiera menu pod przyciskiem, a prawy przycisk na nagłówku przy wskaźniku. Testy mierzą położenie prostokątów w pikselach CSS, również po zamknięciu paska bocznego. Sprawdzają nazwę dostępną dla czytnika, fokus, zaznaczenie tekstu, anulowanie przez Escape, dwuklik, przycięcie spacji i zapis przy Enter, zmianę na pasku i w indeksie. Enter podczas kompozycji IME nie zatwierdza tekstu, kliknięcie przycisku anuluje, a sama spacja wywołuje ostrzeżenie. Porównanie sześciu par obrazów menu i znane różnice zawartości oraz położenia dla odmiennych danych opisano w `window-nav32.md` przy pomiarach nav36. Próba potwierdza obsługę tytułu, bez deklaracji identyczności pikselowej całego menu.

## WIN-56, zakres zgodności

Indeks zawierający układ GPUI v1 z panelem środkowym i trzema dokami zachowuje położenie kart, stan otwarcia i wybór aktywnej linii po zapisie v2 i ponownym uruchomieniu Tauri. Osobne próby sprawdzają odrzucenie martwego terminala oraz brakującej linii, zachowanie sąsiedniej karty i przeciągnięcie istniejącej linii. W tej serii GPUI pomijało układy v2. Późniejszy test otwarcia v2 przez GPUI opisuje [WIN-56](panels559.md#win-56).

## Zmiana aktywnego wątku i praca równoległa

Paczka Combined622.app, SHA-256 programu `fbc5074269f0cebd47beded73fa02358e844dd2c9bfc556f04ece5516253f69d`, zawiera zmiany robocze ADE. Dzienniki Studio w `/tmp/ade-622-47a0/lane622/`.

- WIN-44. `ade/web/e2e/thread-details.e2e.ts` porównuje położenie i rozmiar karty oraz edytora z pomiarami T3 6517 przy szerokościach 1100, 1268, 1269, 1300, 1440 i 1600 px. Próba w `ade/web/e2e/side-chat-ui.e2e.ts` przełącza szczegóły dwukrotnie przez Cmd+Shift+B. W trakcie oczekiwania na odpowiedź testowego agenta ACP pozostają szkic, aktywna tura, przewinięcie 150 px i jeden wysłany prompt.
- WIN-48. W drugim teście tego samego pliku kliknięcie prawym przyciskiem karty Diff nie udostępnia „Open in main view”. Użycie tej akcji na karcie rozmowy pobocznej przenosi sesję do czatu wraz z niezapisanym cytatem i zamyka jej linię.
- WIN-104. `ade/web/e2e/navigation.e2e.ts` odtwarza szkic po nawigacji przyciskami i Cmd+[ oraz Cmd+]. Nowa sesja po powrocie wyłącza Dalej. W indeksie są trzy unikalne identyfikatory. `ade/web/src/navigation.test.ts` obejmuje pominięcie usuniętej sesji i duplikatów. Wyniki tych trzech kryteriów to 4/4 E2E w `more.log` i 23/23 testy nawigacji oraz klawiszy w `navunits.log`.
- WIN-63 i WIN-64. `window.e2e.ts` otwiera drugą sesję w linii z menu wiersza. Cmd+Enter na każdym z obu wierszy przenosi fokus do właściwego edytora z jedną linią w drzewie. Oba szkice pozostają rozdzielone. Po restarcie i ostatniej zmianie tuż przed zamknięciem linii jej szkic wraca w głównym widoku sesji. Brakującą sesję pomija test migracji z WIN-56. Przed poprawką klawiatura pozostawiała fokus na pasku bocznym. Po poprawce wspólna próba WIN-62/63/64 przeszła w `combined.log`.
- Dodatkowe kontrole. W `units.log` przeszło 99/99 testów modelu paska bocznego, kart i układu. Agent ACP w próbach linii działa lokalnie przez `--fake-agent`. Weryfikujemy przypisanie sesji i interakcje okna.
