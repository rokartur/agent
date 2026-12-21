# Odłączanie kart, zapis układu i odzyskiwanie zmian

Wiersz: WIN-57
Data: 2026-12-21
Rewizja: Studio, baza 0f671972cccd99a23e75447e19194781da4b5e05 z lokalnymi zmianami, ADE 0.1.138, CLI 0.1.142. T3 Code Nightly 0.1.18-nightly.20261220.6517, @rokartur/ui 6.0.1.
Wynik: Odmowa zapisu przywraca kartę. Ponowienie po przywróceniu dostępu zapisuje bieżący układ ze zmianami. Test na paczkach nav31 przeszedł na macOS i Linuksie ARM64.
Test: `ade/web/e2e/migration.e2e.ts`, „a failed layout save restores the tab, keeps the window open and offers a retry”, oraz `ade/web/src/layout.test.ts`, „a queued flush retains both edits when the preceding save fails”.

## Odmowa zapisu

1. W tymczasowym profilu włącz odłączanie wątków. Przenieś testowy `index.log` na czas próby i wybierz Pop out w menu czatu.
2. Po błędzie sprawdź obecność jednej karty czatu i jednego okna. Zamknij komunikat, przełącz prawy panel na Files i użyj skrótu wyjścia. Okno pozostaje otwarte z komunikatem „Agent stayed open”.
3. Przywróć indeks i użyj Retry. Proces kończy się prawidłowo. Ostatni rekord układu ma wersję 2 i aktywną pozycję 1 w prawym panelu.
4. W teście kolejki usuń Files, zatrzymaj zapis, usuń Diff i zleć kolejny zapis. Odrzuć pierwszy zapis. Wczytanie drugiego odtwarza tylko Overview w prawym panelu. Kolejne opróżnienie kolejki nie powoduje trzeciego zapisu.

Na Studio w `/tmp/ade-t3-6517.S7fUck` sprawdź `nav31-linux-test.log`, `nav31-migration.log`, `nav31b-units.log` i `nav32-web.log`. Pierwszy przebieg macOS `nav31-winmac.log` zaliczył WIN-57, ale nowa próba WIN-56 odczytała indeks przed zapisem. Po oczekiwaniu na zapis przed bezpośrednim wyjściem z procesu wszystkie 14 prób w `nav31-migration.log` przeszło, w tym ponowienie WIN-57. Suma SHA-256 archiwum nav31 macOS to `41a2a3cf4362e363b6008daaf64fa741910a4c115be16b4b4f9d64a0b0b02a4d`, a Linuksa `cbab1c7e823e77c7b40d3dfe2858a26c750da10b1d2f302a150aa861ffd5af2b`.

## Pozostałe próby

- WIN-53. Wpisz fragment po przewinięciu pliku z 500 wierszami, zmień kartę, wróć i wybierz ostatnią kartę przez Ctrl+Tab. Wcześniej przeglądarka przy ustawianiu fokusu przesuwała dokument z 1026 do 1032,5 px. W nav32 edytor dostaje fokus z opcją `preventScroll`. Test porównuje dokładną pozycję i treść.
- WIN-54 i WIN-55. Testy w `ade/web/e2e/panel-tabs.e2e.ts` obejmują podział w obie strony, przeciąganie do krawędzi, zachowanie edycji, zamykanie pozostałych kart i ochronę Chat, Diff oraz Files. Potrzebne porównanie obrazów.
- WIN-56. Wczytaj układ GPUI v1 z brakującą sesją i nieczynnym terminalem obok istniejącej sesji. Zmień panel, sprawdź indeks v2 i uruchom ponownie. Przeszło także 12 prób rdzenia z filtrem `layout::tests` w `nav32-layout-core.log`. Kierunek GPUI → Tauri działa. Starszy GPUI pomija układ v2. Nie potwierdzono zgodności w obie strony.
- WIN-58. Włącz Settings → Labs → Thread pop-out windows, odłącz z menu tytułu, palety i własnego skrótu. Po wyłączeniu Labs otwarte okno można zwrócić z menu bocznego. Do sprawdzenia pozostają niezależne panele szczegółów i terminala oraz wygląd względem T3.
- WIN-59. Przywrócenie z drugiego okna i Bring back here zapisują szkic przed zamknięciem. Wcześniej prawy panel zasłaniał przycisk. Zamknięcie po przełączeniu na inną rozmowę nie powinno przenosić użytkownika z powrotem ani oznaczać kolejnych odpowiedzi jako przeczytanych. Próbę zwrotu podczas tury CLI opisano poniżej.
- WIN-60. Odłącz kartę przeglądarki. W oknie dodatkowym pojawia się informacja i przycisk powrotu. W głównym pozostaje jedno osadzone okno przeglądarki. Potrzebne porównanie wizualne. Zamknięcie głównego okna z odłączonymi kartami sprawdzono w nav38.

## Regresja szkicu i aktywna tura

W nav32 na macOS przeszło 22/22 prób, na Linuksie 21/22. Gdy okno zniknęło przed upływem 120 ms, w Linuksie wiadomość „after” wracała jako „before”. W teście opóźniono jedynie timer autozapisu w odłączonym rendererze. Zatrzymanie zegara całego kontekstu w próbie diagnostycznej nav31 nie pozwalało nawet zaobserwować pola w głównym oknie i nie rozstrzygało, czy tekst przetrwał. Logi to `nav32-winmac.log`, `nav32-linux-test.log`, `nav31-native-clock.log` i `nav31-native-hold.log`. Linux korzystał z nakładki `nav32-window-test.diff` ograniczonej do testów.

W nav33 edycja w odłączonym oknie od razu rozpoczyna zapis. Gdy poprzedni zapis trwa, kolejka przechowuje najnowszą wersję i zachowuje kontrolę konfliktu z inną kopią. Testy `drafts.test.ts` sprawdzają kolejność zapisu oraz ponowienie po odmowie. Główne okno nadal łączy edycje przez 120 ms. Wyraźne polecenie powrotu czeka na potwierdzenie. Zamknięcie systemowe podczas awarii dysku nie daje takiej gwarancji.

W `nav31-cli2.log` przeszło 22/22 prób współpracy z rzeczywistym CLI i symulowanym serwerem modelu. Po pierwszym błędzie kompilacji pomocniczego programu do obsługi gniazda dołączono w kopii testowej katalog `cli` z modułem `local_socket.rs`. Próby objęły historię, sesje prywatne, przełączanie modelu, rewind, zerwanie połączenia, odmowę i wyścig odpowiedzi. Kolejna próba `nav32-turn.log` przenosi działającą turę do drugiego okna, wpisuje szkic, czeka na żądanie zapisu i wraca do pierwszego. Przed zgodą plik nie istnieje. Po zgodzie pojawia się jeden wpis, obserwator odbiera jedno żądanie oraz jedno rozstrzygnięcie, a szkic pozostaje w polu.

W `nav32-switch.log` przełączenie na inną rozmowę przed zamknięciem okna zmieniało tytuł, ale nie wyświetlało czatu. Nav34 przywraca w takiej sytuacji pozycję czatu w układzie i pomija drugi edytor dla odłączonego wątku. Rozszerzony test przechodzi między obiema rozmowami, sprawdza szkic drugiej i po zamknięciu odłączonego okna sprawdza status odczytu obu sesji.

## Próby po poprawce szkicu

Paczki nav33 na macOS i Linuksie przeszły po dwa powtórzenia obu prób WIN-59. Łącznie 8/8. Logi `nav33-mac-draft.log` i `nav33-linux-draft.log`. Linux użył `nav33-serve-test.diff`, dodającego wyłącznie próbę Playwright. W nav34 macOS zaliczył 23/23 przypadki z rozszerzonym przełączaniem sesji, w tym odczyt niezależnego szkicu drugiej rozmowy i brak duplikatu pierwszego czatu (`nav34-mac.log`).

Porównanie z `apps/web/src/components/ThreadPopoutHost.tsx` wzorca wykazało brak Show window. W nav35 przycisk przywraca i aktywuje istniejące okno. Polecenie natywne przyjmuje wywołanie wyłącznie z okna głównego i rozpoznaje tylko etykiety okien odłączonych. Tekst stanu pustego brzmi „This thread is in its own window”. Przy przeglądarce porównano etykiety w `apps/web/src/browser/BrowserSurfaceSlot.tsx`. Porównanie kodu oraz etykiet nie zamyka odbioru wyglądu.

## Powrót do okna i przewijanie

W nav35 test WIN-53 przekroczył limit podczas oczekiwania na zdarzenie końca przewijania. Gdy obserwator uruchamiał się po zakończeniu ruchu kółka, nie otrzymywał zdarzenia. W teście ustawiono początkowe przesunięcie synchronicznie na 1000 pikseli i pozostawiono sprawdzenie pozycji po powrocie. Przed poprawką fokusu wynik wynosił 992,5 piksela (`nav31-focus-control.log`). Logi `nav35-mac.log`, `nav35-scroll.log` i `nav35-final.log` pokazują kolejno niepowodzenie, 3/3 powtórki oraz 23/23 testy. Linux zaliczył 23/23 z tą samą poprawką testu (`nav35-scroll-test.diff`, `nav35-linux-test.log`). S1, S3, S8 i S13 przeszły w siedmiu konfiguracjach X11 (`nav35lw/summary.txt`).

W sześciu parach obrazów jasnego i ciemnego menu wątku nav35 wiersze miały po 32 piksele i brakowało ikon. Wzorzec miał wiersze po 28 pikseli. Od nav36 menu nagłówka ma osobną klasę stylów i używa komponentu Icon. Menu paska bocznego zachowuje dotychczasowe odstępy. Test WIN-58/59 sprawdza obecność maski wyszukiwania, wysokość wiersza i szerokość menu przed włączeniem Labs.

## Porównanie menu i źródło ikon

W `nav36-live.log` na Studio przeszły obie próby wizualne. Dla każdej szerokości 720, 1100 i 1440 px w obu motywach menu ADE ma szerokość 251 px i zaczyna się na y=41 px. Wzorzec ma 251,08 px i y=40,93 px. Przesunięcie w poziomie wynosi 5,88 px przy różnych nazwach projektów oraz dodatkowej nazwie gałęzi w ADE. Wysokość ADE wynosi 457 px wobec 485 px w T3. W T3 pod Rename thread jest „Regenerating…”. ADE pomija ten wiersz, ponieważ nie ma podłączonego generowania tytułu. Do odtworzenia wybierz tytuł po pierwszej turze. Kolejna próba powinna użyć identycznych danych projektu i porównać obie aplikacje w trakcie generowania oraz po jego zakończeniu. Pliki na Studio to `nav36-live-geometry.log` i sześć par `pair-nav36-live-thread-actions-*.png`. W dwunastu porównaniach ekranów początkowych wartości różnic względem T3 w `nav36-home-visual-counts.log` pozostały takie same jak w nav35. Próby funkcjonalne zakończyły się wynikiem 23/23 na macOS w `nav36-final.log`.

W nav37 moduł `virtual:icons` dobiera też grafiki dla ustawień, diagnostyki i typów plików. Prywatne repozytorium i submoduł na Studio wskazywały `e6bd1bc567e0e42f2a71641daa9bb56f90afb799`. Spośród 66 nazw 44 wskazują grafiki ze wspólnego zestawu, a 22 wymagają Lucide. Bez submodułu wszystkie 66 pochodzi z Lucide. Próby `src/icons.test.ts` oraz `e2e/settings-browser.pw.ts` sprawdzają oba warianty, w tym dekodowanie maski Appearance przy szerokości 700 px. Logi `nav37-settings-final.log` (24/24) i `nav37-rail.log` (1/1 w kopii publicznej). Dodatkowa próba na gotowych modułach w Chromium zdekodowała każdy URL, rysowała ikonę na płótnie 24 × 24 i wymagała przynajmniej jednego nieprzezroczystego lub częściowo widocznego piksela. Wynik w `nav37-render.log` to 242/242 pozycje w każdym wariancie. Suma SHA-256 modułu ikon użytego w kompilacjach nav38 dla macOS i Linuksa to `2a401af1fb03b7dd525d3c30250b239226e85eba2df42a38297300deac265524`.

## Zamknięcie głównego okna

W nav36 po odłączeniu Diff i Files zamknięcie głównego celu CEF pozostawiało proces uruchomiony po 10 sekundach (`nav37-exit.log`). Poprzedni test wysyłał do aplikacji polecenie quit, które zakończyło proces niezależnie od liczby okien. W nav38 `WIN-60: closing the main window closes both detached windows` czeka na trzy oddzielne okna, zamyka tylko cel główny i sprawdza kod wyjścia przed odłączeniem sterownika. Nie używa polecenia quit. Próba dotyczy zamknięcia przez CEF, bez aktywnej tury.

Na macOS nowy przypadek przeszedł 3/3 w `nav38-close.log`. W osobnej pełnej serii 24/24 prób okien przeszło na każdym z obu systemów ARM64 (`nav38-final.log`, `nav38-linux-test.log`). Zamykanie pozostałych okien po zniszczeniu głównego pomija zwrot kart do nieistniejącego renderera. Przy żądaniu zamknięcia w trakcie tury aplikacja próbuje najpierw użyć mechanizmu potwierdzania wyjścia w głównym widoku. Dla tej ścieżki pozostaje do sprawdzenia natywny przycisk zamykania podczas tury na wszystkich platformach.

W `nav38-live.log` na macOS przeszło 9/9 prób, w tym 7 ustawień i diagnostyki oraz 2 zbierające materiały porównawcze. W `nav38-live-geometry.log` sześć pomiarów potwierdziło geometrię menu nav36. Wszystkie 12 wyników w `nav38-home-visual-counts.log` jest identycznych z wynikami nav36. Brakuje wizualnego potwierdzenia WIN-60. W T3 `BrowserSurfaceSlot.tsx` wyświetla komponent Empty z odstępem 24 px i nagłówkiem 20 px, w ADE `pop-out.tsx` odstęp wynosi 12 px, a tekst 14 px. Aby porównać, otwórz przeglądarkę, odłącz jej kartę i zestaw widok zastępczy w obu motywach przy tej samej wielkości okna.

## Niestabilny terminal w Linux ARM64 nav42

WIN-59 pozostaje otwarty. Paczka ma SHA-256 `dcf9641294d6643a68850de7da050430ceca6ea19cd23a32b295c3c352128a3e`. Scenariusz `ade/web/e2e/window.e2e.ts`, „a detached terminal keeps the shell, cwd, size, searchable scrollback and single input stream”, używa nowego testowego HOME, powłoki /bin/sh i prawdziwego PTY. Pierwsze polecenie zmienia katalog, zapisuje PID i wymiary, następnie program czeka na odpowiedzi terminala. Po odłączeniu powtarzamy pomiar i sprawdzamy, czy proces i katalog pozostały te same. Po zwrocie oczekujemy poprzednich wymiarów i pojedynczego zapisu.

Na macOS obie serie nav42 przeszły ten scenariusz. Na Linuksie pierwsza próba w `nav42-linux-test.log` przeszła. W drugiej, `nav42-linux-confirm.log`, w ciągu 5 s nie pojawiła się treść start.size. W izolacji 4/5 prób w `nav42-linux-pty.log` przeszło, a w jednej brakowało treści popup.pid po zamknięciu programu kontrolnego. Dotyczy to różnych etapów próby. Bez dodatkowych danych nie można potwierdzić, czy powłoka otrzymała pełny wiersz ani czy zmienił się proces.

Próby diagnostyczne ustawiały ENV w tymczasowej powłoce i śledziły wyłącznie polecenia testowe. W `nav42-linux-pty-trace.log` przeszło 5/5 prób z pomiarem fokusu i opóźnieniem po wpisaniu. Po usunięciu opóźnienia i pomiaru fokusu przeszło 8/8 w `nav42-linux-pty-fast.log`. Tymczasowych zmian nie przeniesiono do aplikacji ani stałego testu. Diagnostyka zmienia warunki pracy powłoki. W razie kolejnego braku zapisu porównać w tym samym przebiegu kolejność zdarzeń klawiatury, zapisy do PTY i stan procesu. Nie powtarzać automatycznie polecenia użytkownika, bo mogło już zostać wykonane.

Po usunięciu tymczasowego śledzenia powłoki w `nav42-linux-check.log` przeszło 54/54 prób. Próba odłączanego terminala trwała 10,4 s. Przyczyna dwóch wcześniejszych niepowodzeń pozostaje nieustalona.
