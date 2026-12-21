# Aktywność sesji

## Zakres i kryteria przed zmianą

Punktem odniesienia dla sesji są [widok GPUI](../../ade/src/ui/activity.rs), [test powiadomień GPUI](../../ade/src/main.rs) oraz [dane aktywności](../../ade/core/src/activity.rs). T3 Code nie ma identycznej strony sesji. Jego `apps/web/src/components/workflows/WorkflowInbox.tsx` wyznacza podział okna, filtrowanie, zachowanie w wąskim oknie i nawigację. W `apps/web/src/components/Sidebar.tsx` znajdują się operacje na wielu wątkach i oznaczenie jako nieprzeczytane.

| ID | Oczekiwany rezultat | Przypadek brzegowy |
|---|---|---|
| ACT-01 | Kliknięcie pokazuje wpis. Shift wybiera zakres, Cmd lub Ctrl dodaje i usuwa pozycje. Wybrany zestaw można oznaczyć jako przeczytany lub zarchiwizować. | Odświeżenie nie może zmienić zaznaczenia na inne identyfikatory. Przerwane zapisy muszą być widoczne i możliwe do ponowienia. |
| ACT-02 | Dzwonek i lista pokazują wszystkie oczekujące sesje, w tym starsze niż setna, bez zarchiwizowanych. | „Mark all read” nie zamyka ani nie ukrywa oczekującej zgody. |
| ACT-03 | Podgląd odzwierciedla ostatnią dostępną odpowiedź, również z żywego serwera CLI. Wczytywanie logów odbywa się poza wątkiem okna. | Cofnięte wypowiedzi i treści sprzed odtworzenia serwera nie wracają w podglądzie. |
| ACT-04 | Filtr zawęża widoczne wyniki i czynności zbiorcze do zgodnych sesji. Klawiatura pozwala przeglądać listę i otwierać sesje. | Na długiej liście aktywny wpis pozostaje osiągalny mimo wirtualizacji. Wpisywanie w filtrze nie wyzwala skrótów nawigacji. |
| ACT-05 | Wąskie okno pokazuje listę albo szczegóły. Powrót zachowuje filtr i miejsce na liście. | Długie nazwy nie wypychają przycisków poza okno. |
| ACT-06 | Po archiwizacji można cofnąć operację i zachować poprzednią sekcję sesji. | Nieudana operacja nie powinna pokazywać sukcesu ani kasować wyboru. |
| ACT-07 | Lista obsługuje rodzaj zdarzenia i kierunek sortowania, jak Inbox w T3 Code. Zaznaczenie można oznaczyć jako nieprzeczytane. | Ukryte wpisy zachowują swój stan. Wyszukiwanie tekstowe nie wyłącza filtra rodzaju. |
| ACT-08 | Przy szerokościach 720, 1100 i 1440 px w obu motywach zmiana preferencji ograniczania ruchu zachowuje dostępne nazwy, role, stan i akcje. Oba ustawienia przechodzą skan axe. | W najwęższym oknie lista i podgląd są osobnymi widokami. W pozostałych oknach podgląd zaczyna się przy 42% szerokości. Zrzuty przy skali ekranu 2× mają rozmiar w pikselach CSS. |

## Odtworzenie

W złożonym przebiegu paczki bazowej [test zaznaczenia](../../ade/web/e2e/activity.e2e.ts) osiągnął limit 60 s podczas Shift+klik na widocznym i aktywnym przycisku „SECOND”. Wokół błędu wystąpiły komunikaty o braku modelu u dostawcy i przekroczeniu pamięci kafelków CEF. Na tej samej paczce po odizolowaniu `PATH` wszystkie trzy testy przeszły po trzy razy łącznie w 46,9 s. Czas samego scenariusza zaznaczenia wyniósł 4,3 s, 7,3 s i 4,2 s. Te wyniki nie potwierdzają samodzielnie jednej przyczyny wcześniejszego przekroczenia czasu.

## Uzupełniające kryteria

- Dzwonek powinien otworzyć najstarszą sesję także wtedy, gdy jest ona poza pierwszą setką. Po odczytaniu dwóch wpisów zmniejsza się liczba oczekujących, a „Mark all read” usuwa pozostałe nieprzeczytane wyniki.
- Nowe drzewo robocze bez zakończonych odpowiedzi powinno otrzymać oznaczenie „New worktree” i pusty podgląd. Cofnięty fragment nie może się pojawić w wyszukiwaniu ani w podglądzie po restarcie.
- Zgłoszenie jakiegokolwiek naruszenia przez axe w obrębie Activity przerywa próby obu motywów i ustawień ruchu.

## Sprawdzone poprawki

Testy uruchomiono 20 grudnia 2026 r. na macOS 27.3 arm64 z Chromium 156, Bun 1.5.0, Playwright 1.66.0 i rustc 1.100.1. Każdy test listy dostaje własny katalog domowy z syntetycznym indeksem, projekt i logi oraz wbudowany proces testowy przy otwarciu pustej rozmowy. [Test rzeczywistej sesji](../../ade/web/e2e/serve.e2e.ts#L57) sprawdza dodatkowo dane z działającego programu `agent serve` z lokalnym symulatorem dostawcy HTTP.

| Etap | Obserwacja |
|---|---|
| Kod wyjściowy | Dwa testy Rust ujawniły powrót starej odpowiedzi i brak starszych sesji oczekujących na użytkownika. W oknie brakowało cofnięcia archiwizacji, filtrowania i obsługi długiej listy. |
| Pierwsza paczka po zmianach | 5/6. Wirtualizacja pokazała wiersz po przejściu na koniec listy, ale Enter na przycisku nie otwierał rozmowy. Skrót dopuszcza teraz przycisk tylko w obszarze listy. |
| Druga paczka | 8/8 w 26,4 s, także po wprowadzeniu filtrów, kierunku sortowania i nieudanych zapisów. |
| Trzecia paczka | Nowy skan axe zgłosił błąd WCAG 2.5.3. Skrócona nazwa przycisku pomijała widoczny czas, projekt i odpowiedź. Przycisk używa teraz treści wiersza, z dodatkowym komunikatem „Unread” dla czytnika ekranu. |
| Czwarta paczka | **8/8 w 26,1 s.** Skan axe w jasnym i ciemnym motywie nie wykazał naruszeń o wadze `serious` lub `critical` w sekcji Activity. Przeszło też 5/5 testów Rust. |
| Mac Studio, `nav2` | Przy szerokości 460 px nawigacja otwierała się ze schowanym paskiem bocznym. Próba znalezienia niewidocznego dzwonka nie powiodła się. Po otwarciu paska przyciskiem „Toggle main sidebar” test przeszedł w 4,4 s, a następnie przeszło 8/8 scenariuszy Activity w [zestawie 22 testów](serve-e2e.md#mac-studio). |
| Mac Studio, `nav3` | Ponownie przeszło 8/8 scenariuszy Activity, w tym wąski widok, cofnięcie po błędzie IPC oraz skan dostępności motywów jasnego i ciemnego. |
| Mac Studio, `nav5` | **9/9 w 35,8 s.** Nowy test ACT-08 porównał widok i dostępność w trzech rozmiarach okna, przy obu ustawieniach ruchu i obu motywach. |
| Mac Studio, `nav6` | **9/9 w 47,1 s.** ACT-08 trwał 12,3 s. W 16 skanach axe nie wystąpiły problemy o wadze `serious` lub `critical` w Activity. W każdej z ośmiu par drzewo dostępności pozostało takie samo po przejściu na ograniczony ruch. |
| Mac Studio, `nav7` | Przy pełnej kontroli axe 10/11, w ostatnim teście błędnie oczekiwano liczby w nazwie dzwonka mimo braku nieprzeczytanych wpisów. Po uwzględnieniu nazwy „Notifications” przy pustej liście przeszło **11/11 w 1,2 min**. Żaden z 18 skanów axe w obrębie Activity nie zgłosił naruszenia. |

Sumy SHA-256 pierwszych trzech wersji i paczki bazowej są w [wynikach sesji](serve-e2e.md). Czwarta paczka powstała z lokalnych zmian względem `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af`. Suma SHA-256 `ade-tauri` wynosi `684e669bcd8cd9bcdbf76a3efe1232502c606a52fc01b530fc96dee4b3e341af`, a archiwum `ffd9a22124343fe74052dca4dc4005a5aa381d387b1b49e958374c5d60e32f94`.

| ID | Dowód |
|---|---|
| ACT-01 | [Test zaznaczenia](../../ade/web/e2e/activity.e2e.ts#L98) sprawdza zwykłe kliknięcie, Shift, Cmd lub Ctrl i zmianę obu wpisów w indeksie. [Odrzucenie zapisu](../../ade/web/e2e/activity.e2e.ts#L240) zachowuje zaznaczenie do ponowienia. |
| ACT-02 | [Dzwonek i lista](../../ade/web/e2e/activity.e2e.ts#L51) pokazują wynik tury. [Próba 121 wpisów](../../ade/web/e2e/activity.e2e.ts#L133) potwierdza pełny licznik i dostęp do najstarszego wpisu. [Test rdzenia](../../ade/core/src/activity.rs#L197) obejmuje starsze prośby i archiwum. |
| ACT-03 | [Podsumowanie zdarzeń](../../ade/core/src/activity.rs#L174) pomija cofniętą historię i tekst sprzed ponownego odtworzenia. [Żywa sesja](../../ade/web/e2e/serve.e2e.ts#L57) zwraca najpierw `needs_you`, po zgodzie `finished` z odpowiedzią i po wznowieniu nową odpowiedź. Sesje CLI bez lokalnego zapisu otrzymują podgląd po dołączeniu do serwera. |
| ACT-04 | [Długa lista](../../ade/web/e2e/activity.e2e.ts#L133) obsługuje End, Shift+Home, Escape, /, J, K, Cmd lub Ctrl+A i Enter. Operacja na 10 znalezionych pozycjach zachowuje stan wpisu poza filtrem. |
| ACT-05 | [Zmiana szerokości](../../ade/web/e2e/activity.e2e.ts#L183) sprawdza tytuł długości 220 znaków, widoczność przycisku otwierania, powrót do filtra, fokus i położenie podziału w pikselach CSS. |
| ACT-06 | [Odmowa archiwizacji i cofnięcia](../../ade/web/e2e/activity.e2e.ts#L258) wynika z kontrolowanej zmiany długości prywatnego indeksu, którą test następnie cofa. Sprawdza komunikat błędu i ponowienie obu operacji bez zmieniania funkcji IPC. Cofnięcie zachowuje przypięcie. |
| ACT-07 | [Rodzaj i porządek](../../ade/web/e2e/activity.e2e.ts#L290) łączą filtr „Failed” z wyszukiwaniem tekstu i odwrotną kolejnością. Stan ukrytej pozycji pozostaje bez zmian. |
| ACT-08 | [Porównanie dostępności](../../ade/web/e2e/activity.e2e.ts#L329) ustawia trzy rozmiary przez CDP `Emulation.setDeviceMetricsOverride` ze skalą ekranu 2×. Dla każdej szerokości i obu motywów wykonuje skany axe oraz porównuje migawki drzewa dostępności przy ustawieniach `no-preference` i `reduce`. W trybie kompaktowym bada osobno listę i podgląd, otwarcie sesji w obrębie okna oraz powrót fokusu. |

## Porównanie widoku

[Inbox w T3 Code](https://github.com/pingdotgg/t3code/blob/3f4e5a218213c8885d9fe10f2c4478829385e5fc/apps/web/src/components/workflows/WorkflowInbox.tsx#L1118-L1308) przeznacza na listę 42% szerokości od 48 rem, z ograniczeniami od 340 do 620 pikseli CSS. Pomiary gotowej aplikacji w skali ekranu 2× potwierdziły wszystkie trzy wartości. Węższy tryb pokazuje jeden panel naraz.

| Obszar okna w pikselach CSS | Pomiar |
|---|---|
| 460 × 680 | Lista zajmowała 460 px. Po kliknięciu podgląd o szerokości 460 px zastąpił listę. Powrót odtworzył fokus i filtr. |
| 720 × 620 | Lista i podgląd pokazywały się osobno. Przycisk otwierania sesji mieścił się w oknie. Po powrocie fokus wrócił na pierwszy wiersz. |
| 768 × 780 | Początek podglądu w punkcie x = 340 px. |
| 1100 × 780 | Początek podglądu w punkcie x = 462 px. Sama lista miała 461 px i prawą krawędź o grubości 1 px. W oknie listy o wysokości 625 px zamontowano 18 ze 121 przycisków. |
| 1440 × 900 | Początek podglądu w punkcie x = 604,8 px z dokładnością do 0,05 px. |
| 1680 × 780 | Początek podglądu w punkcie x = 620 px. |

W przebiegu `nav6` zapisano po dwie wersje kolorystyczne każdego z czterech widoków z ACT-08. Zrzuty przy skali ekranu 2× mają rozmiar okna w pikselach CSS, potwierdzony odczytem wymiarów PNG. Nazwa pliku zaczyna się od `activity-`, potem zawiera rozmiar `compact`, `default` lub `wide` i motyw `light` albo `dark`. Wąski podgląd ma dodatkowy przyrostek `-detail`. Suma SHA-256 listy kontrolnej ośmiu plików wyniosła `e3bb424cf9eadddec43f612e59535d71c23438fc24489153dec719c537d0e195`.

Źródło T3 pokazuje [jednowierszową pozycję zadania](https://github.com/pingdotgg/t3code/blob/3f4e5a218213c8885d9fe10f2c4478829385e5fc/apps/web/src/components/workflows/WorkflowInbox.tsx#L1521) o wysokości 32 px. W Activity dodatkowe wiersze z rodzajem, projektem i fragmentem odpowiedzi pochodzą z GPUI. Przy 1100 px zmierzona wysokość bez odpowiedzi wyniosła 50 px, z odpowiedzią 68 px. To porównanie wymiarów opiera się na kodzie widoku T3 i pomiarach ADE. T3 nie udostępnia tej samej listy sesji do bezpośredniego nałożenia ekranów z jednakowymi danymi.

## Sesje w tle i lista aktywności

- Wiersze: NTF-06, NTF-08, NTF-09
- Data: 2026-12-20, Mac Studio, macOS 27.3 arm64.
- Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` i zmiany robocze z zestawienia `nav7`, SHA-256 `39c3817040163e6d85d70cee47b8cc2a3c6eb390216357864835c08cf3776cbb`. Paczka Agent 0.1.138, SHA-256 archiwum `c13de3095d6470f3327a65a6015dc87304fa1bf10f790608841252f4c9ac5371`, pliku wykonywalnego `d40987506040525ea4bbe13e4a7a2f28fa6910514842b547625780c39c0eedf7`. Agent CLI 0.1.142, SHA-256 `25573db79e7809ce7137a135a4e7b9fe1dae70c3f8e76249f9fe86d7a6284496`.
- Test: [Lista, klawiatura i obsługa błędów](../../ade/web/e2e/activity.e2e.ts), [dwie rzeczywiste sesje z lokalnym symulatorem dostawcy HTTP](../../ade/web/e2e/serve-panels.e2e.ts#L871).
- Wynik: 11/11 testów Activity na paczce oraz 1/1 w 22,7 s na dwóch połączonych sesjach CLI.

1. W dwóch rozmowach w jednym repozytorium test przełączył aktywną rozmowę z paska bocznego podczas strumienia, zaczekał na prośbę o zgodę i zakończył poprzednią turę. Tylko ukryta rozmowa miała znacznik `unread` w indeksie. W oknie pojawiły się odpowiednio „Done” i „Needs you”. Po zakończeniu pokazanej tury obie flagi w indeksie były wyłączone i żadna sesja nie miała znacznika „Done”.
2. Lista pokazała „Needs you” i „Finished” z tekstem odpowiedzi serwera. W osobnych próbach [filtr ograniczył listę do „Failed”](../../ade/web/e2e/activity.e2e.ts#L290), a [nowe drzewo robocze](../../ade/web/e2e/activity.e2e.ts#L480) dostało „New worktree” i pusty podgląd. Cofnięty tekst nie wrócił w podglądzie ani wynikach wyszukiwania po ponownym uruchomieniu okna. [Test długiej listy](../../ade/web/e2e/activity.e2e.ts#L133) przeszedł do pozycji 121, choć okno montowało tylko widoczne wiersze z zapasem. Węższy widok miał osobny podgląd oraz powrót do filtra.
3. „Mark all read” zmieniło stan wyłącznie zakończonej rozmowy. Dzwonek przeszedł z dwóch oczekujących sesji do jednej i pozostawił przycisk „Mark all read” nieaktywny. Kliknięcie sesji w dzwonku przywróciło widoczną prośbę. Przed odmową drugi klient zarejestrował zero rozstrzygnięć. Po odmowie zniknął licznik i można było wysłać kolejną wiadomość. Na dysku nie powstał plik.

- Porównanie: [Geometria listy i podglądu](#porównanie-widoku) odpowiada podziałowi T3 Inbox. Statusy pochodzą z Activity w ADE. W obu motywach przy 1100 × 780 px wiersz „Needs you” miał bursztynową kropkę, „Done” zieloną. Okno dzwonka wyświetlało najpierw aktywną prośbę, następnie zakończoną rozmowę. Na stronie po kliknięciu „Mark all read” została jedna kropka przy prośbie i nieaktywny przycisk. Na Studio zrzuty zapisano w `serve-tests/runs/nav7-bell-shots`, po dwa dla `unread-1100` i `pending-1100`. Zestawienie SHA-256 ośmiu zrzutów ACT-08 z `nav7-activity-final-shots` ma sumę `32130580a90ac4a21bf39eecbde1322d2901f22dfd2fa140d5daed00a683e0e7`. [Próba 104 oczekujących sesji](../../ade/web/e2e/activity.e2e.ts#L421) potwierdziła pełną liczbę w nazwie dostępnej, napis „9+” i możliwość otwarcia najstarszego i najnowszego wiersza. Nie mierzono na tej podstawie plakietki systemowego Docka.

## Dzwonek i licznik plakietki

- Wiersz: NTF-07
- Data: 2026-12-20, Mac Studio, macOS 27.3 arm64.
- Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af`, Agent 0.1.138 [nav17](serve-e2e.md#mac-studio), SHA-256 paczki `99b46870877b69ab08596991546e0dec9794f68c0e988d3bb256946223b6bcb8`.
- Test: [104 oczekujące sesje](../../ade/web/e2e/activity.e2e.ts#L421) oraz [dwie sesje z trwającą prośbą o zgodę](#sesje-w-tle-i-lista-aktywności). W pierwszej próbie do osobnego profilu wpisano 104 nieprzeczytane wyniki i jedną aktywną rozmowę. Test obserwował zwieńczone sukcesem żądania `set_badge` w uruchomionej aplikacji. Odczytywał wyłącznie ich liczbowe pole `count`.
- Wynik: `nav17-bell-all` 1/1 w 5,5 s. Z listy zawierającej 104 pozycje test otworzył najstarszą rozmowę „JOB-0”, a następnie najnowszą „JOB-103”. Za każdym razem zgadzały się identyfikator otwartej rozmowy, brak flagi `unread` w indeksie i liczba pozycji w ponownie otwartym oknie. Po pierwszym wyborze plakietka otrzymała 103, po drugim 102, po „Mark all read” zero. Osobna próba z aktywnym pytaniem potwierdziła, że oznaczenie wyników jako przeczytanych pozostawia oczekującą prośbę.
- Porównanie: W obu motywach przy 1100 × 780 px dzwonek pokazuje „9+” i ogłasza pełną liczbę „Notifications, 104 waiting”. Ostatni z 104 wierszy można przewinąć do widoku i wybrać. Sprawdzono wartości przekazane przez IPC do obsługi plakietki. Sposób rysowania liczby przez Dock macOS zależy od systemu i nie był mierzony. Dwa zrzuty znajdują się w `serve-tests/runs/nav17-bell-all-shots` na Studio, SHA-256 wykazu `1804f2196409cb0e5e0171923a24ff3f9d7252f2b83ff50a029946e9c542be72`.

## Polecenia weryfikujące

Po zbudowaniu paczki i zainstalowaniu zależności frontendu można powtórzyć przebieg w katalogu głównym repozytorium.

```sh
(cd ade && cargo test -p ade-core --locked activity::tests)
(cd ade && rustup run stable cargo clippy -p ade-core -p ade-tauri --all-targets --locked -- -D warnings)
export ADE_APP="$PWD/ade/dist/tauri/Agent.app/Contents/MacOS/ade-tauri"
export ADE_E2E_PORT=23160
results=$(mktemp -d /tmp/ade-t3-activity-results.XXXXXX)
export ADE_ACTIVITY_SHOTS="$results/screens"
(cd ade/web && bun run e2e activity.e2e.ts --output="$results/playwright")
```
