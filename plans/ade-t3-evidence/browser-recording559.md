# Nagrywanie karty przeglądarki

Wiersz: WEB-10

Data: 2026-12-22

Rewizja: Studio ARM64. ADE 0.1.138 ze zmianami roboczymi. Odniesienie: T3 Code 3f4e5a2, `browserRecording.ts`, `PreviewView.tsx` i schemat ustawień `preview.ts`.

W menu karty „Record tab…” otwiera ustawienia nagrania. Po wybraniu „Start recording” ADE pobiera obraz tylko z wybranego widoku i koduje WebM/VP8 bez dźwięku. W ustawieniach urządzenia i przy nagrywaniu dostępne są docelowe 30 lub 60 FPS (domyślnie 30), kursor i opcjonalne nakładki kliknięć oraz skrótów. Obie nakładki są domyślnie wyłączone. Etykiety skrótów powstają z rozpoznanych poleceń przeglądarki. Moduł nagrywania nie nasłuchuje wpisywanego tekstu. Dane kursora dotyczą głównej ramki i wygasają po trzech sekundach bez odbiorcy.

## Weryfikacja

Test: `bun run e2e e2e/browser.e2e.ts -g WEB-10` w aplikacji CEF w izolowanym profilu na Studio.

Wynik: WEB-10 przeszedł na obu systemach, łącznie z analizą odtwarzanego pliku i odczytem preferencji po ponownym uruchomieniu.

- macOS ARM64, RecordPrefs559.app, SHA-256 pliku wykonywalnego `6bd8c9f597248357f0ad623981aac9a11b275369cea5a7688c25468596cff4a0`. W `/tmp/ade-622-47a0/chat559/recordPrefsB559/log` przeszły 2/2 próby, w tym ponowne otwarcie profilu po nagrywaniu.
- Linux ARM64, Ubuntu 24.04 w Xvfb z Openboxem, SHA-256 pliku wykonywalnego `5e11ac4491c11d6ff8b80250eb5f5c27cdce21cf5c350ed8b8337efc1e2ac6a8`. W `/tmp/ade-622-47a0/primary559/recordTabE.log` test WEB-10 przeszedł w 9,6 s.
- [Playwright](../../ade/web/e2e/browser.e2e.ts) otworzył lokalną stronę, wybrał 60 FPS, włączył kliknięcia i skróty, kliknął stronę i aktywował skrót paska adresu. Chromium odtworzył wynikowy plik. Test analizował kolor sygnału kliknięcia i ciemne tło etykiety skrótu na klatkach białej strony. Po ponownym uruchomieniu aplikacji sprawdził zapis obu przełączników oraz docelowej liczby klatek. Test podstawił schowek i program otwierający folder. Oba otrzymały ścieżkę zapisanego pliku w testowym Downloads.
- TypeScript, oxlint i Vitest 2760/2760, 238 plików (`recordTabWebE559.log`). [Test jednostkowy](../../ade/web/src/browser-recording.test.ts) zatrzymuje rejestrację dwa razy podczas pobierania pierwszej klatki. Odpowiedź po zatrzymaniu nie uruchamia kodera ani zapisu. Sprawdzono także pustą listę i sam nagłówek bez klatek.

## Granice próby

Prędkość zależy od czasu pobrania obrazu i kodowania. Test sprawdza wybór liczby klatek, nie gwarantuje wydajności 60 FPS. Obraz mieści się w 1920 × 1080. Rejestrator kończy nagranie przy zmianie aktywnej karty lub po zebraniu około 60 MiB danych. Limit zapisu wynosi 64 MiB. Próby dotyczyły natywnych kart w kompilacjach debug. Nie obejmowały Windows ani zdalnego strumieniowania.

W serii Rust na Studio przeszło 1220 testów Tauri, w tym odrzucenie pustego nagrania i kontrola uprawnień IPC (`recordRust559.log`, 332 poza filtrem). W rdzeniu przeszły 362 testy, 6 pominięto i 114 było poza filtrem (`recordRust559-core.log`). Szersza próba przeglądarki dała 4/4 na macOS i 2/4 w Ubuntu. WEB-10 i nawigacja przeszły na obu systemach. W Ubuntu dwie próby edytora zrzutu zwróciły stan hidden po zamknięciu okna edycji (`primary559/recordTabF.log`). Przyczynę usunięto, opis niżej.

## Karta zasłonięta przez interfejs na Linuksie

Chromium podnosi okno interfejsu przy jego pierwszej aktywacji. Interfejs i karty mają wspólnego rodzica X11, więc trafiał nad kartę. Karta była wtedy zasłonięta, nie przyjmowała kliknięć i zgłaszała stronie stan hidden aż do kolejnego przełączenia. Zdarzenia ConfigureNotify zapisano w `/tmp/ade-622-47a0/primary559/placeOrderA.log`. Błąd występował też z `ADE_LINUX_WINDOW=off`, w 4 z 9 uruchomień.

Wątek okna w [focus.rs](../../ade/tauri/src/linux_window/focus.rs) odkłada teraz interfejs na spód po każdej takiej zmianie. Zastąpiło to podnoszenie karty w `browser_place`, które działało tylko przy sprzyjającej kolejności zdarzeń. Na Ubuntu ARM64 przeszło 27/27 prób: WEB-09 7/7, WEB-10, nawigacja i edytor zrzutu po 4/4 oraz osiem prób kolejności okien (`stack2A.log`, `stack2B.log`, `stack2C.log`). Po ponownej kompilacji przeszło kolejne 6/6. Test the_apps_page_stays_under_a_browser_tab sprawdza kolejność na serwerze X, a cały moduł linux_window przeszedł 25/25. Próby dotyczyły X11. Wayland nie był sprawdzany.
