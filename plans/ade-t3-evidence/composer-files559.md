# Załączniki w kompozytorze

Wiersze: CHAT-30
Data: 2026-12-22
Rewizja: ADE 0.1.138, Studio, macOS ARM64. Podpisany program Upload559.app miał SHA-256 `93f25828d7e4bf72edcf78468a11aeb662401696f9defed0884b473628106fc7`.
Test: W `ade/web` wykonano `bunx playwright test e2e/composer-files.e2e.ts --timeout 80000` oraz `bunx vitest run src/{media,composer-uploads,composer-stash,mobile-ipc,mobile-transport}.test.ts`. Dzienniki Studio są w `/tmp/ade-622-47a0/win559/`.
Wynik: W Upload559.app przeszły pierwsze 3 testy E2E w 16,9 s (`heic-up1.log`). Vitest zaliczył 70/70 przypadków w pięciu plikach (`hvit2.log`). Po odświeżeniu zależności źródłowych w kopii testowej `bunx tsc --noEmit` nie zgłosił błędów (`hweb3.log`).

- W jednym komunikacie wysłano zdjęcie HEIC oraz HEIF o ogólnym typie MIME. Oba pliki w magazynie miały rozszerzenie JPG i sygnaturę JPEG. Przy obu obrazach test sprawdził podgląd JPEG. Uszkodzony HEIF pozostawił tekst i błąd w edytorze, bez rekordu użytkownika. Dekoder działa w osobnym workerze tej samej aplikacji, przy dotychczasowym CSP.
- Dla pliku binarnego o rozmiarze 50 MiB + 1 bajt test wstrzymał odczyt drugiej porcji. Enter pozostawił tekst w edytorze i nie uruchomił agenta. Po wznowieniu sprawdzono dokładny rozmiar, brak podglądu data URL oraz ponowne otwarcie szkicu po restarcie i wysłanie tej samej ścieżki do agenta testowego.
- Testy jednostkowe obejmują 100 plików, odmowę przy 101., 10 MiB na obraz i 80 MiB na wszystkie obrazy, limit 50 MiB dla innych plików oraz 2 GiB lokalnie i dla adresów Tailscale. Sprawdzono pobieranie fragmentu pliku na połączonym urządzeniu, zgodność ze starszym serwerem i wznowienie zerwanego przesyłania.
- W testach Rust model ACP użył odsyłacza do pliku przekraczającego 50 MiB. Test serwera HTTP otworzył transfer o zadeklarowanym rozmiarze 2 GiB i odmówił po przekroczeniu limitu o bajt. Granice 2 GiB sprawdzono na deklaracjach rozmiaru. Nie przesyłano pełnych 2 GiB przez fizyczny tunel Tailscale. Sesje prywatne zachowują pliki w pamięci i nie korzystają z dyskowej ścieżki dużych transferów.

## Powtórzenie z upuszczaniem na inną rozmowę

Na podpisanym ReviewImage559.app, SHA-256 `1394ea5d0bd5a05806a7f9b1160ea2293218129df9244614ec9cdc22029b4e8f`, przeszło 7/7 testów w 31,2 s (`heic-review1.log`). Uruchomiono `bunx playwright test e2e/composer-files.e2e.ts e2e/sidebar-sections.e2e.ts e2e/desktop.e2e.ts e2e/transcript.e2e.ts -g 'CHAT-30|BAR-64|WIN-07|CHAT-35' --timeout 80000`. Cztery próby CHAT-30 obejmują poprzednie trzy oraz upuszczenie HEIC na nieaktywną sesję. W jej szkicu zachował się tekst i pojawił JPEG. Przeszły też regresje plików na pasku bocznym, wklejania dużego tekstu i ochrony wklejonych kluczy.

W `/tmp/ade-622-47a0/reviewbind559.log` na Studio zaliczono 147/147 testów Tauri. Wśród nich `the_pairing_and_upload_must_agree_on_the_large_file_route` sparował klienta przez zadeklarowany adres `.ts.net` oraz oddzielnie przez zwykły adres HTTPS. Serwer przyjął odpowiednio 2 GiB oraz 50 MiB, odmówił po dodaniu jednego bajtu i nie zwiększył limitu po zmianie adresu na lokalny. Test używa żądań HTTP lokalnego laboratorium.
