# Przeglądarka: DevTools w wydaniu i Agent jako domyślna przeglądarka

Paczki użyte w obu sekcjach, jeśli krok nie mówi inaczej, wersja 0.1.138:

- macOS 27.3 arm64 na Mac Studio, `Agent.app` w wersji release, podpis ad hoc (`scripts/sign-tauri.sh`). SHA-256 pliku `ade-tauri`: `007f49acf16af9f51a4df15253f5eab633b3f3b86c630be51eb11d0bfb919c38`.
- Ubuntu 24.04 arm64 w kontenerze bez sieci (uid 1000, bez dodatkowych uprawnień, Xvfb), `ADE-linux-aarch64.tar.gz` w wersji release. SHA-256 archiwum: `ef4fe2db9a753c32c6982cc26717c5862ddefd3e714325b45f5ac82945fe12d5`, pliku `ade-tauri`: `94510900a96a725fcf3d86c82625261166e48d6a4eda8fd6d65d62bd812d836f`.

Po poprawkach z przeglądu (kod aplikacji 020fc7237c7044ee8f35157e16902e3f224509a7) testy obu sekcji powtórzono na nowszych paczkach 0.1.138: macOS arm64 w wersji debug, plik `ade-tauri` `dc771884dbaa7de17fa0c4a200c1e27a47541365839e1e34f611713b6a4d1cad`, i Linux arm64 w wersji release, archiwum `b3b72334ee1ee5650b13b43df9ff35432adf5a923999185cec82d9b2f6f9e5b3`, plik `ade-tauri` `5a86478947edc4f27929a952aad51ca9a47c789d51d58bd300e3387413e9c42a`. Niżej to „nowsze paczki”.

## WEB-04

Wiersz: WEB-04

Data: 2026-12-23

Rewizja: 05cab8d2dd5c3924a8d09cdefa6f87a185450579 (DevTools). Paczki zbudowano z drzewa 1ce0b6f141401334c320f009d512aece87e79551.

Wynik: częściowy. Szukanie na stronie, wyciszenie karty, DevTools, czyszczenie cookies i cache oraz odzyskiwanie po awarii strony działają w paczkach release na macOS i Linuksie. Brakuje przypadku brzegowego: strumieniowanej karty, która mówi, że szukanie nie działa. Takich kart jeszcze nie ma, powstaną w WEB-01.

Test: `ade/web/e2e/browser-web.e2e.ts`, `browser.e2e.ts` i `browser-tabs.e2e.ts`, `browser::tests` w `ade-tauri`.

Luka przed zmianą: wydanie nie miało DevTools. Menu `⋮` pomijało pozycję, a stary test dopuszczał jej brak. Teraz funkcja `devtools` w Tauri i jego środowisku CEF jest włączona zawsze, a okna samej aplikacji wyłączają ją poza kompilacją debug.

Kroki i wyniki:

1. „Open DevTools inspects the tab's page in any build, and Clear cache empties it (WEB-04)”. Karta otwiera stronę z lokalnego serwera. Drugie pobranie zasobu z `max-age` nie dociera do serwera. Po „Clear cache” dociera. „Open DevTools” otwiera jedno okno `devtools://`, którego tytuł wskazuje badaną stronę. W wydaniu `toggle-dev-tools` dla okna aplikacji zwraca odmowę, a F12 nie otwiera drugiego okna. macOS release: 5,3 s. Linux release: 10,2 s.
2. „the ⋮ menu has T3 Code's entries in its order, and each does what it says” wymaga teraz pozycji „Open DevTools” w każdej kompilacji. Ten sam test sprawdza „Clear cookies”. macOS i Linux: przeszedł.
3. „a worktree server opens from the start page, navigates, finds, zooms and takes the page's keys” sprawdza szukanie na stronie. macOS i Linux: przeszedł.
4. „a tab's sound is muted by the browser itself and stays so” (WIN-51, WEB-04). macOS release: przeszedł. Linux: przeszedł na nowszej paczce release (7,1 s).
5. „a page whose process ends starts again by itself, and after the third time waits to be asked”. macOS i Linux: przeszedł.

Na nowszych paczkach wszystkie pięć testów przeszło na obu systemach.

## WEB-08

Wiersz: WEB-08

Data: 2026-12-24

Rewizja: 1b0faca871ef3fa7b01509941a26bf793d7ec973. Kroki na paczkach release wykonano na 1ce0b6f141401334c320f009d512aece87e79551. Przebiegi w CI: 0e5d347d i 1bd2e805.

Wynik: częściowy. Gotowa jest połowa o domyślnej przeglądarce, razem z przypadkiem brzegowym: link bez otwartej przeglądarki tworzy sesję bez projektu ze zmaksymalizowaną przeglądarką. Passkeys nie zaczęto: w kodzie `ade/` nie ma obsługi WebAuthn ani jej testu. Na macOS wymagają uprawnienia `com.apple.developer.web-browser.public-key-credential`, o które właściciel musi wystąpić do Apple, oraz profilu aprowizacji i osoby do próby.

Test: `ade/web/e2e/desktop-links.e2e.ts` (sześć testów „WEB-08”), `ade/web/src/desktop-links.test.ts` (dwa testy), `desktop::links::tests::web_pages_and_html_files_are_links_and_never_folders` w `ade-tauri`.

Luka przed zmianą: `Info.plist` zgłaszał tylko schemat `agent`, więc macOS nie wymieniał Agenta wśród przeglądarek, a link `http` był odrzucany. Teraz paczka zgłasza też `http`, `https` i strony HTML.

Kroki i wyniki:

1. macOS, prawdziwy LaunchServices. Kopia paczki dostaje własny identyfikator i podpis ad hoc, żeby link nie trafił do innego Agenta na tym komputerze. Po rejestracji `NSWorkspace.URLsForApplicationsToOpenURL` wymienia ją wśród przeglądarek. `open -a <kopia> http://127.0.0.1:…` otwiera nową sesję ze zmaksymalizowaną przeglądarką, a `open -a <kopia> plik.html` drugą kartę. Domyślna przeglądarka Studia przed i po teście jest ta sama. Test wyrejestrowuje i usuwa kopię. Release: 16,8 s.
2. Kolejne linki otwierają się jako karty przeglądarki, którą widać, także gdy przyjdą dwa naraz. Gdy widać Ustawienia, link zaczyna nową sesję. Szkic innej sesji zostaje, do agenta nic nie jest wysyłane. macOS i Linux: przeszedł.
3. Link przy otwartej przeglądarce bieżącej sesji nie zmienia rozmiaru panelu. macOS i Linux: przeszedł.
4. Dwa linki podane przy starcie trafiają do jednej sesji. macOS i Linux: przeszedł.
5. Link do pull requesta podłączonego projektu otwiera widok pull requestów. Pull request obcego repozytorium oraz własny przy wyłączonym `pr_links_open_in_app` otwierają przeglądarkę. macOS i Linux: przeszedł.
6. „a page that comes while another session starts waits for it”. Test wstrzymuje start sesji, którą zaczął użytkownik, i wtedy przychodzi link. Link czeka, a po starcie otwiera się we własnej sesji, bez komunikatu o błędzie. Wcześniej kończył się błędem i przepadał; to poprawka z przeglądu. Nowsze paczki: macOS 3,3 s i trzy powtórzenia, Linux 6,9 s.

Na nowszych paczkach cały plik `desktop-links.e2e.ts` dał na macOS 18 z 18, na Linuksie 17 i 1 pominięty (macOS). Pierwszy przebieg na macOS miał dwa niepowodzenia. W kroku 6 test oczekiwał braku kontenera powiadomień, który jest na stronie zawsze; teraz sprawdza, że nie ma w nim powiadomień. Krok 1 uruchomiono z katalogiem wyników w `/tmp`, czego dotyczy uwaga niżej.

Przebiegi w CI, 2026-12-24. Sześć testów „WEB-08”:

- macOS 26 arm64, przebieg 51427270660 (rewizja 0e5d347d): 6 z 6, razem z „macOS lists the app among its browsers and hands it a page and an HTML file” (11,1 s, prawdziwy LaunchServices runnera).
- Ubuntu 24.04 x86-64, ten sam przebieg: 5 z 5; test LaunchServices jest tylko na macOS.
- Windows Server 2025, przebieg 51465713445 (kod 1bd2e805): 4 z 4, w tym oba przypadki brzegowe: „a web page from another app opens beside the open browser, else in a new session without a project” i „a connected project's pull request opens in the pull requests view, any other in the browser”. Pominięte są test LaunchServices i „pages a launch is started with share one session”, bo jego uruchomienie to skrypt powłoki.

Symulowane: w punktach 2–6 link przychodzi jako argument uruchomienia, agent i `gh` to skrypty testowe, strony podaje lokalny serwer. Nie sprawdzono wyboru Agenta w Ustawieniach systemowych, bo zmieniłby domyślną przeglądarkę Studia, ani podpisu Developer ID.

Uwaga do powtórzenia: macOS nie wymienia aplikacji leżących w katalogach tymczasowych (`/tmp`, `/var/folders`), dlatego kopia leży w `test-results`.

## Sąsiednie testy i ograniczenia

Liczby poniżej dotyczą paczek z rewizji 1ce0b6f1. Przebiegi na nowszych paczkach opisuje [agent-browser-w1.md](agent-browser-w1.md#stabilność-i-sąsiednie-testy).

- macOS release, siedem plików e2e w jednym przebiegu, przy średnim obciążeniu Studia około 50: 42 z 51 testów przeszło, w tym wszystkie WEB-04 i WEB-08. Z dziewięciu niepowodzeń sześć to `Teardown watchdog expired` przy zamykaniu ([znany objaw](teardown.md)), trzy to przekroczone 5 s oczekiwania.
- Te dziewięć testów powtórzono przy obciążeniu 11–14 na trzech paczkach. Release z tą zmianą: 8/9 i 9/9. Debug z tą zmianą: 9/9. Paczka debug bez tej zmiany: 9/9 i 8/9. Oba niepowodzenia to ten sam test, „a page that cannot be reached is tried again where it was, and a load can be stopped (WEB-03)”: po zatrzymaniu ładowania zostaje komunikat o błędzie strony. Test jest niestabilny także bez tej zmiany. Przyczyny nie ustalono. Na nowszych paczkach przeszedł raz na macOS i raz na Linuksie.
- Linux release: `browser-web`, `browser`, `desktop-links` i `terminal-browser`: 34 przeszły, 1 pominięty (macOS).
- Windows: w tej rundzie niczego nie uruchomiono. Późniejszy przebieg WEB-08 jest [wyżej](#web-08).
