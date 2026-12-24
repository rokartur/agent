# Import cookies z innej przeglądarki

## Kreator importu

Wiersz: WEB-07
Data: 2026-12-24
Rewizja: gałąź `ade-w2-cookies`, baza `d5e2b573`, zmiany „read cookies from Chrome, Safari, Firefox, Zen and Helium”, „add a wizard that imports browser cookies”, „keep the window's native features beside a second page” i „skip a cookie that cannot be read instead of failing the import”. ADE 0.1.138. Przebiegi w CI: 0e5d347d i 1bd2e805. Wzorzec: T3 Code `3f4e5a218213c8885d9fe10f2c4478829385e5fc`.
Wynik: Kreator i odmowa polityki działają w zbudowanej aplikacji na macOS, Linuksie i Windows, na profilach przygotowanych na potrzeby prób. Otwarte pozostają próby na prawdziwym Safari i Chrome na macOS, które wymagają właściciela.
Test: `ade/web/e2e/browser-import.e2e.ts`, `ade/web/src/browser-import.test.tsx`, `ade/web/src/browser-settings.test.tsx`, testy `browser::import` w `ade-tauri`.

| Paczka | Wersja | SHA-256 |
| --- | --- | --- |
| macOS ARM64, debug, podpis ad hoc, plik `ade-tauri` | 0.1.138 | `09449fa52814706123640be139e57c78e2fdc0fcff4018e287a0a4c8d584ad62` |
| Linux ARM64, release, `ADE-linux-aarch64.tar.gz` | 0.1.138 | `f6307aa999c6e2462525f4aab5f3a0ab1c763b090c0811048e7c27d0c2d17906` |

Wyniki poniżej dotyczą tych paczek, chyba że punkt mówi inaczej.

### Kroki

1. Settings → Browser → Browser profiles → **Add profile**. Menu ma **Blank profile** i grupę **Import from** z przeglądarkami, które na tym komputerze mają cookies. W domu próby z samym Firefoksem widać tylko Firefoksa.
2. Wybór przeglądarki otwiera kreator. Po lewej wybiera się jej profil, po prawej nowy profil Agenta albo istniejący. **Cancel** niczego nie importuje i nie tworzy profilu.
3. **Import** kopiuje cookies. Podsumowanie podaje liczbę zaimportowanych i pominiętych oraz witryny pominiętych. Nowy profil pojawia się na liście z nazwą przeglądarki.
4. Karta w tym profilu wysyła cookies do strony. W profilu, do którego nic nie zaimportowano, nie wysyła żadnego.

### Co pokazały próby w aplikacji

- Firefox, macOS i Linux. Z siedmiu cookies trzy trafiły do nowego profilu. Trzy zostały pominięte i nazwane w podsumowaniu: partycjonowane, z kontenera i takie, którego nazwa nie jest tekstem UTF-8. Jedno wygasłe odpadło bez liczenia. Kreator pokazuje przy profilu „Cookies: 5”, bez partycjonowanych i z kontenera, jak T3 Code. Serwer na 127.0.0.1 dostał trzy właściwe wartości, a skrypt strony nie widział tego z HttpOnly. Cookie sesyjne przetrwało zamknięcie i ponowne otwarcie strony. Ten sam import do profilu Default dał ten sam wynik, a **Clear cookies and cache** usunęło wszystko.
- Po imporcie plik `cookies.sqlite` był bajt w bajt taki sam i nic nie powstało obok niego. Wartości cookie nie było na standardowym wyjściu błędów aplikacji ani w żadnym pliku poza magazynami przeglądarki.
- Zen, macOS i Linux. Ten sam profil w folderze Zen dał ten sam wynik: 3 zaimportowane, 3 pominięte.
- Funkcje systemowe okna po imporcie, macOS i Linux. Przed importem, po nim i z otwartą kartą przeglądarki działają `project_pick_folder`, `voice_model_import`, `snapshot_watch`, `snapshot_take` i `provider_acp_login`. Wybory folderu i modelu podstawia zmienna środowiskowa próby. `snapshot_take` i `provider_acp_login` kończą się swoją zwykłą odmową, bo nie ma zdjęcia ani takiego dostawcy.
- Folder upuszczony na pasek boczny po imporcie, macOS. Trafia na listę projektów. Upuszcza go program AppKit `sidebar-drop.swift`.
- Uruchomiona przeglądarka, macOS i Linux. Kreator prosi o jej zamknięcie. **I’ve quit it** przy działającej przeglądarce niczego nie zmienia, a polecenie wywołane z pominięciem okna zwraca `browserRunning`. Po zakończeniu procesu kreator idzie dalej bez zaczynania od nowa.
- Chrome i Helium, macOS. Cookies zaszyfrowane jak w Chromium (`v10`, skrót hosta) otworzył klucz z pęku kluczy, dla każdej przeglądarki z jej własnego wpisu. Bez wpisu kreator pokazał „Couldn’t import from Chrome” albo „Couldn’t import from Helium” i nie utworzył profilu. Po dodaniu wpisu **Try again** zakończyło import. Partycjonowane cookie zostało pominięte.
- Chrome i Helium, Linux. Osobno sprawdzono stałe hasło Chromium (`v10`) i hasło z gnome-keyring (`v11`), w tym brak wpisu i ponowienie.
- Safari, macOS. Z pliku zapisanego przez macOS przeszło 8 cookies, a 1 partycjonowane zostało pominięte.
- Safari bez Full Disk Access, macOS. Kreator pokazuje „Let Agent read Safari’s cookies”, **Continue** jest nieaktywne, a **Allow** kieruje do `Privacy_AllFiles`. Polecenie zwraca `needsFullDiskAccess`. Po uzyskaniu dostępu kreator sam pokazuje **Allowed** i przechodzi do importu. Tekst mówi, że dostęp można potem cofnąć.
- Polityka `browserCookieImport: false`, Linux. Menu pokazuje „Orchard's policy does not allow importing browser cookies.” jako nieaktywną pozycję. Oba polecenia wywołane wprost odmawiają: lista źródeł jest pusta, a import kończy się błędem z nazwą organizacji. **Blank profile** nadal działa.

### Prawdziwe przeglądarki na profilach tymczasowych

Próba z pierwszej paczki tej gałęzi (`95a4c790…3a25dc`), nie powtórzona po poprawkach. Jednorazowo w kontenerze Linux ARM64, poza repozytorium, z przeglądarkami z Playwright. Każda odwiedziła stronę na 127.0.0.1, która ustawiła trzy zwykłe cookies i jedno partycjonowane w ramce. Potem profil skopiowano w miejsce Firefoksa albo Chrome w domu próby i zaimportowano kreatorem.

- Firefox 162.0.1 z domyślnym oddzielaniem witryn: 3 zaimportowane, 1 pominięte (`embed.localhost`). Tabela miała wersję 17, a partycjonowany wiersz `originAttributes` równe `^partitionKey=…`.
- Firefox 162.0.1 z ustawieniami Playwright, które wyłączają partycjonowanie: 4 zaimportowane. Przeglądarka zapisała wtedy to cookie jako zwykłe.
- Chromium 161.0.8219.4 z `--password-store=basic`: 3 zaimportowane, 1 pominięte (`embed.localhost`).

### Co było symulowane

- Profile, cookies i klucze przygotowały testy. Nie czytano profilu, pęku kluczy ani ustawień prywatności żadnego użytkownika.
- Pęk kluczy na macOS to osobny plik w domu próby, z wpisem dostępnym dla badanej aplikacji bez pytania. Prawdziwego pytania macOS o wpis Chrome nie sprawdzono.
- Odmowę pliku Safari w aplikacji daje biblioteka testowa wczytana przez `DYLD_INSERT_LIBRARIES`. Zwraca EPERM, czyli błąd, na którym opiera się rozpoznanie braku dostępu. Test jednostkowy `safari_asks_for_full_disk_access_when_the_system_refuses_its_file` dostaje ten sam błąd od jądra, z `sandbox-exec`. Prawdziwego przełącznika w System Settings nikt nie zmieniał. Paczka z hardened runtime nie wczyta tej biblioteki, więc test jest tam pomijany.
- Uruchomionego Firefoksa zastępuje proces pomocniczy i jego dowiązanie `lock`. Blokadę `fcntl` drugiego procesu sprawdza test jednostkowy.
- Zen i Helium to profile przygotowane w ich folderach. Samych przeglądarek nie uruchamiano.
- Test polityki zapisuje plik całego komputera. Działa tylko w kontenerze i w GitHub Actions, także na macOS i Windows. Na Studio go nie uruchamiano, bo zmieniłby jego ustawienia.

### Znalezione i naprawione

- Pierwsza wersja gubiła cookies sesyjne, bo Chromium usuwa je z ostatnim widokiem profilu. Trzymanie samego kontekstu wystarczyło na macOS, ale nie na Linuksie. Teraz niewidoczny widok, przez który trafiły cookies, żyje do końca pracy aplikacji. Test sprawdza to na obu systemach.
- Po imporcie, a wcześniej także przy otwartej karcie przeglądarki, okno ma więcej niż jedną stronę. Tauri nie daje wtedy `WebviewWindow`. Odrzucało wybór folderu, SnapShots, import modelu głosu i logowanie ACP. Folder upuszczony na okno ginął, kliknięte powiadomienie nie wysuwało okna, a boty wysyłały powiadomienia także przy Agencie na wierzchu. Restart do aktualizacji nie widział odłączonej karty z otwartą stroną. Te miejsca pytają teraz o okno i jego własną stronę.
- Próba kontrolna upuszczenia: paczka z tego samego drzewa, ale ze starym nasłuchem w `sidebar.tsx` i `composer-folder.ts` nie przeszła kroku upuszczenia po imporcie ani razu na 5 prób. Z poprawką przeszło 5 z 5. Upuszczenia na pole wiadomości po imporcie osobno nie sprawdzono, ma ten sam nasłuch. Wysunięcie okna po kliknięciu powiadomienia, ciszę botów i odłączoną kartę przy aktualizacji sprawdzono tylko w kodzie.
- Jedno cookie z nazwą, wartością, ścieżką lub hostem spoza UTF-8 przerywało cały import z Firefoksa i Chrome. Teraz zostaje pominięte i policzone. Testy jednostkowe psują każde z tych pól osobno.
- Baza na udziale sieciowym Windows miała adres, którego SQLite nie przyjmuje. Adres poprawiono, a test otwiera plik przez udział `\\127.0.0.1\C$`. Ten test (`a_database_is_found_under_any_name_and_on_a_share`) przeszedł na Windows w przebiegu 51427270660.
- Sprawdzenie kodu dla Windows wykryło nieużywany import, który zatrzymałby clippy w CI.

### Różnice wobec T3 Code

- Partycjonowane cookies Safari i Firefoksa są pomijane i liczone.
- Baza zamkniętej przeglądarki jest czytana na miejscu, tylko do odczytu. Kopia powstaje tylko wtedy, gdy obok bazy jest niepusty dziennik. Baza cookies ma go po awarii przeglądarki. `SafariTabs.db`, z której pochodzą nazwy profili Safari, może mieć go zawsze, gdy Safari działa. Agent z Full Disk Access kopiuje ją wtedy przy każdym otwarciu menu **Add profile**, jeszcze przed wyborem przeglądarki. Kopia leży w folderze tylko dla użytkownika, znika po odczycie, a resztę po przerwanym odczycie usuwa start aplikacji.
- Chrome na Windows nie jest obsługiwany, bo klucz jest związany z samą przeglądarką.

### Sprawdzenia

- macOS: `cargo fmt --check -p ade-tauri`, `cargo clippy -p ade-tauri --all-targets --locked -- -D warnings`, `cargo test -p ade-tauri --locked` (1658 testów), a w `ade/web` `bun run fmt`, `lint`, `typecheck` i `test` (2928 testów, 2 pominięte). Wszystkie przeszły.
- macOS, paczka z tabeli: cały `browser-import`, 7 testów przeszło, a test polityki był pominięty.
- macOS, ta sama paczka: `add-project`, `acp-login`, `browser-web`, `browser-tabs`, `window-snapshot`, `bots` (dwa testy), `desktop-links`, `thread-links`, VOX-03 i CHAT-32. Przeszły wszystkie, z jednym powtórzeniem opisanym niżej.
- macOS, upuszczanie folderu po imporcie, na przemian: paczka ze starym nasłuchem 0 z 5, paczka z tabeli 5 z 5. W tych próbach żadne okno nie zasłaniało miejsca upuszczenia.
- Wcześniej, gdy na Studio pracowały równolegle inne zestawy, upuszczenie nie doszło trzy razy: raz w BAR-13, raz w CHAT-32 i raz po imporcie. BAR-13 i CHAT-32 nie robią importu. Powtórzone przeszły: BAR-13 trzy razy, CHAT-32 raz, próba po imporcie osiem razy. Przyczyny nie ustalono. Możliwe, że miejsce zasłaniało okno innego zestawu.
- Linux ARM64 w kontenerze bez sieci, paczka z tabeli: `browser-import` dwa razy z rzędu, po 6 testów z testem polityki, a 2 testy Safari były pominięte. Osobny przebieg z gnome-keyring (klucz `v11` Chrome i Helium): też 6. `browser-web`: 6 testów.
- W pierwszym przebiegu na Linuksie, przy obciążeniu Studio około 35, dwa testy `browser-import` przekroczyły czas: import z Firefoksa czekał na zamknięcie strony, a test Chrome na połączenie z aplikacją. W trzech następnych przebiegach to nie wróciło.
- Linux ARM64: `fmt`, `clippy` i testy `ade-tauri` (1670) przeszły.

### Przebiegi w CI, 2026-12-24

`browser-import.e2e.ts`, paczki release zbudowane w tych przebiegach:

| Test | macOS 26 arm64, 51427270660 | Ubuntu 24.04 x86-64, 51427270660 | Windows Server 2025, 51465713445 |
|---|---|---|---|
| „cookies come from Firefox into a new profile, without the partitioned ones, and into one there is” | przeszedł | przeszedł | przeszedł |
| „cookies come from Zen, and the window goes on with all it did before” | przeszedł | przeszedł | przeszedł |
| „a browser that runs is to be quit first, and one that quit is read without starting over” | przeszedł | przeszedł | przeszedł |
| „Chrome's cookies open with the key its keychain has, and only once it has it” | przeszedł | przeszedł | pominięty: Chrome nie jest tam obsługiwany |
| „Helium's cookies open with the key its keychain has, and only once it has it” | przeszedł | przeszedł | przeszedł |
| „Safari's cookies come over but for the partitioned one” | przeszedł | nie dotyczy | nie dotyczy |
| „Safari's cookies wait for Full Disk Access, and come once it is given” | przeszedł | nie dotyczy | nie dotyczy |
| „a policy against it leaves no way to import, in the menu or past it” | przeszedł | przeszedł | przeszedł |

Na Windows klucz Helium zawija prawdziwe DPAPI konta runnera, a „uruchomiona” przeglądarka to proces, który trzyma plik `parent.lock` na wyłączność. Test polityki zapisuje na runnerze prawdziwy plik polityki całego komputera i go usuwa.

Testy Rust `browser::import` przeszły w przebiegu 51427270660 na trzech systemach. Na Windows są wśród nich `windows_unwraps_the_key_it_wrapped_for_this_user`, `on_windows_a_browser_runs_while_it_lets_nobody_else_open_its_files`, `each_browser_is_looked_for_where_its_system_keeps_it` i `a_windows_profile_opens_with_the_key_windows_wrapped_unless_it_is_sealed_to_the_browser`. Trzeci pilnuje też, że Chrome na Windows nie jest szukany, więc nie ma go w menu. Ostatni sprawdza odmowę dla klucza związanego z przeglądarką.

### Pozostaje

Właściciel: import z prawdziwego Safari po włączeniu Full Disk Access i po jego cofnięciu oraz import z prawdziwego Chrome z pytaniem macOS o pęk kluczy, na podpisanej paczce.
