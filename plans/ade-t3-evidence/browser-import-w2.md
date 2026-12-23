# Import cookies z innej przeglądarki

## Kreator importu

Wiersz: WEB-07
Data: 2026-12-23
Rewizja: gałąź `ade-w2-cookies`, baza `d5e2b573`, zmiany „read cookies from Chrome, Safari, Firefox, Zen and Helium” i „add a wizard that imports browser cookies”. ADE 0.1.138. Wzorzec: T3 Code `3f4e5a218213c8885d9fe10f2c4478829385e5fc`.
Wynik: Kreator działa w zbudowanej aplikacji na macOS (Apple Silicon) i na Linuksie ARM64 na profilach przygotowanych na potrzeby prób. Odmowa polityki działa na Linuksie w oknie i po stronie Rust. Otwarte pozostają Windows (CI) oraz próby na prawdziwym Safari i Chrome na macOS, które wymagają właściciela.
Test: `ade/web/e2e/browser-import.e2e.ts`, `ade/web/src/browser-import.test.tsx`, `ade/web/src/browser-settings.test.tsx`, testy `browser::import` w `ade-tauri`.

| Paczka | Wersja | SHA-256 |
| --- | --- | --- |
| macOS ARM64, debug, podpis ad hoc, plik `ade-tauri` | 0.1.138 | `9dfd120193f169eaacb4f7d8631693ab28648485dc6fe95d35bfb9453dba0db7` |
| Linux ARM64, release, `ADE-linux-aarch64.tar.gz` | 0.1.138 | `95a4c79087cd46122150512beccf850dcb9e4cc4063f0ff9ee2aabd8ca3a25dc` |

### Kroki

1. Settings → Browser → Browser profiles → **Add profile**. Menu ma **Blank profile** i grupę **Import from** z przeglądarkami, które na tym komputerze mają cookies. W domu próby z samym Firefoksem widać tylko Firefoksa.
2. Wybór przeglądarki otwiera kreator. Po lewej wybiera się jej profil, po prawej nowy profil Agenta albo istniejący. **Cancel** niczego nie importuje i nie tworzy profilu.
3. **Import** kopiuje cookies. Podsumowanie podaje liczbę zaimportowanych i pominiętych oraz witryny pominiętych. Nowy profil pojawia się na liście z nazwą przeglądarki.
4. Karta w tym profilu wysyła cookies do strony. W profilu, do którego nic nie zaimportowano, nie wysyła żadnego.

### Co pokazały próby w aplikacji

- Firefox, macOS i Linux. Z sześciu cookies trzy trafiły do nowego profilu. Dwa zostały pominięte i nazwane w podsumowaniu: partycjonowane i z kontenera. Jedno wygasłe odpadło bez liczenia. Serwer na 127.0.0.1 dostał trzy właściwe wartości, a skrypt strony nie widział tego z HttpOnly. Cookie sesyjne przetrwało zamknięcie i ponowne otwarcie strony. Ten sam import do profilu Default dał ten sam wynik, a **Clear cookies and cache** usunęło wszystko.
- Po imporcie plik `cookies.sqlite` był bajt w bajt taki sam i nic nie powstało obok niego. Wartości cookie nie było na standardowym wyjściu błędów aplikacji ani w żadnym pliku poza magazynami przeglądarki.
- Uruchomiona przeglądarka, macOS i Linux. Kreator prosi o jej zamknięcie. **I’ve quit it** przy działającej przeglądarce niczego nie zmienia, a polecenie wywołane z pominięciem okna zwraca `browserRunning`. Po zakończeniu procesu kreator idzie dalej bez zaczynania od nowa.
- Chrome, macOS. Cookies zaszyfrowane jak w Chrome (`v10`, skrót hosta) otworzył klucz z pęku kluczy. Bez wpisu Chrome kreator pokazał „Couldn’t import from Chrome” i nie utworzył profilu. Po dodaniu wpisu **Try again** zakończyło import. Partycjonowane cookie zostało pominięte.
- Chrome, Linux. Osobno sprawdzono stałe hasło Chromium (`v10`) i hasło z gnome-keyring (`v11`), w tym brak wpisu i ponowienie.
- Safari, macOS. Z pliku zapisanego przez macOS przeszło 8 cookies, a 1 partycjonowane zostało pominięte.
- Safari bez Full Disk Access, macOS. Kreator pokazuje „Let Agent read Safari’s cookies”, **Continue** jest nieaktywne, a **Allow** kieruje do `Privacy_AllFiles`. Polecenie zwraca `needsFullDiskAccess`. Po uzyskaniu dostępu kreator sam pokazuje **Allowed** i przechodzi do importu. Tekst mówi, że dostęp można potem cofnąć.
- Polityka `browserCookieImport: false`, Linux. Menu pokazuje „Orchard's policy does not allow importing browser cookies.” jako nieaktywną pozycję. Oba polecenia wywołane wprost odmawiają: lista źródeł jest pusta, a import kończy się błędem z nazwą organizacji. **Blank profile** nadal działa.

### Prawdziwe przeglądarki na profilach tymczasowych

Jednorazowa próba w kontenerze Linux ARM64, poza repozytorium, z przeglądarkami z Playwright. Każda odwiedziła stronę na 127.0.0.1, która ustawiła trzy zwykłe cookies i jedno partycjonowane w ramce. Potem profil skopiowano w miejsce Firefoksa albo Chrome w domu próby i zaimportowano kreatorem.

- Firefox 162.0.1 z domyślnym oddzielaniem witryn: 3 zaimportowane, 1 pominięte (`embed.localhost`). Tabela miała wersję 17, a partycjonowany wiersz `originAttributes` równe `^partitionKey=…`.
- Firefox 162.0.1 z ustawieniami Playwright, które wyłączają partycjonowanie: 4 zaimportowane. Przeglądarka zapisała wtedy to cookie jako zwykłe.
- Chromium 161.0.8219.4 z `--password-store=basic`: 3 zaimportowane, 1 pominięte (`embed.localhost`).

### Co było symulowane

- Profile, cookies i klucze przygotowały testy. Nie czytano profilu, pęku kluczy ani ustawień prywatności żadnego użytkownika.
- Pęk kluczy na macOS to osobny plik w domu próby, z wpisem dostępnym dla badanej aplikacji bez pytania. Prawdziwego pytania macOS o wpis Chrome nie sprawdzono.
- Odmowę pliku Safari w aplikacji daje biblioteka testowa wczytana przez `DYLD_INSERT_LIBRARIES`. Zwraca EPERM, czyli błąd, na którym opiera się rozpoznanie braku dostępu. Test jednostkowy `safari_asks_for_full_disk_access_when_the_system_refuses_its_file` dostaje ten sam błąd od jądra, z `sandbox-exec`. Prawdziwego przełącznika w System Settings nikt nie zmieniał. Paczka z hardened runtime nie wczyta tej biblioteki, więc test jest tam pomijany.
- Uruchomionego Firefoksa zastępuje proces pomocniczy i jego dowiązanie `lock`. Blokadę `fcntl` drugiego procesu sprawdza test jednostkowy.
- Zen i Helium sprawdzono w testach jednostkowych: położenie profili, nazwy i liczbę cookies. Import korzysta z tego samego kodu co Firefox i Chrome. W aplikacji ich nie uruchamiano.
- Test polityki zapisuje plik całego komputera. Działa tylko w kontenerze i w GitHub Actions. Na macOS nie był uruchomiony, bo zmieniłby ustawienia Studio.

### Znalezione i naprawione

- Pierwsza wersja gubiła cookies sesyjne, bo Chromium usuwa je z ostatnim widokiem profilu. Trzymanie samego kontekstu wystarczyło na macOS, ale nie na Linuksie. Teraz niewidoczny widok, przez który trafiły cookies, żyje do końca pracy aplikacji. Test sprawdza to na obu systemach.
- Sprawdzenie kodu dla Windows wykryło nieużywany import, który zatrzymałby clippy w CI.

### Różnice wobec T3 Code

- Partycjonowane cookies Safari i Firefoksa są pomijane i liczone.
- Baza zamkniętej przeglądarki jest czytana na miejscu, tylko do odczytu. Kopia powstaje tylko wtedy, gdy po awarii został dziennik. Znika po odczycie, a resztę po przerwanym imporcie usuwa start aplikacji.
- Chrome na Windows nie jest obsługiwany, bo klucz jest związany z samą przeglądarką.

### Sprawdzenia

- macOS: `cargo fmt --check -p ade-tauri`, `cargo clippy -p ade-tauri --all-targets --locked -- -D warnings`, `cargo test -p ade-tauri --locked` (1655 testów), a w `ade/web` `bun run fmt`, `lint`, `typecheck` i `test` (2928 testów, 2 pominięte). Wszystkie przeszły.
- macOS, paczka z tabeli: `browser-import`, `browser-web` i `browser-tabs`, 16 testów przeszło, a test polityki był pominięty. Po dodaniu warunku dla hardened runtime ponowiono `browser-import`: 5 przeszło, 1 pominięty.
- Linux ARM64 w kontenerze bez sieci, paczka z tabeli: `browser-import` i `browser-web`, 10 testów przeszło, a 2 testy Safari były pominięte. W osobnym przebiegu z gnome-keyring przeszły 4 testy `browser-import` i próby z prawdziwymi przeglądarkami.
- Linux ARM64: te same `fmt`, `clippy` i testy `ade-tauri` (1667) przeszły.
- We wcześniejszym przebiegu na macOS, przy dwóch zestawach e2e naraz, dwa testy `browser-web` skończyły się błędem „teardown watchdog” przy zamykaniu aplikacji. To objaw opisany w `teardown.md`. W trzech kolejnych przebiegach nie wrócił.

### Pozostaje

1. Windows: `cargo test -p ade-tauri --release --locked` oraz `browser-import.e2e.ts` w `tauri.yml` na `windows-latest`. Lokalnie przeszło tylko clippy samych plików importu dla `x86_64-pc-windows-msvc`, bez uruchomienia testów.
2. Właściciel: import z prawdziwego Safari po włączeniu Full Disk Access i po jego cofnięciu oraz import z prawdziwego Chrome z pytaniem o pęk kluczy, na podpisanej paczce.
