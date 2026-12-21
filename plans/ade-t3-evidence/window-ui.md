# Geometria i interakcja okna

Wzorzec z profilu tymczasowego macOS, 0.1.18-nightly.20261220.6517, 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Klient bez skonfigurowanych dostawców, po wybraniu pominięcia logowania oraz uruchomienia bez agenta. Zrzuty w skali wyświetlacza 2, porównania w pikselach CSS, język en-US. Przed zmianami okno miało 1200 × 800 i cały nagłówek nad panelem. T3 Code ma 1100 × 780, stałą szerokość lewego panelu do chwili zmiany przez użytkownika, wąską szufladę i osobne przyciski historii.

## Warunki przed zmianą

| ID | Zachowanie | Brzeg |
|---|---|---|
| WIN-101 | Puste okno w rozmiarze 1100 × 780. Panel 256 px plus krawędź, nagłówek ma 52 px, przyciski historii po prawej od marki. Środek nagłówka i przycisków powitalnych wypada przy x=678,5. | Przy szerokości poniżej 768 px panel nie może przesłaniać kompozytora. Przycisk otwiera go nad rozmową, Escape go zamyka. |
| WIN-102 | Wyszukiwanie, nowy wątek, aktywny projekt i przełączanie panelu działają myszą i z klawiatury. | Brak projektu wyłącza tworzenie w nieistniejącym projekcie. Start without a project nadal otwiera osobny katalog szkicu. |
| WIN-103 | Uchwyt wzdłuż krawędzi zmienia szerokość panelu. Dwuklik przywraca domyślną wartość. | Przeciąganie poza okno nie pozostawia aktywnego gestu, zmiana profilu nie przenosi szerokości. |
| WIN-104 | Wstecz i Dalej odwiedzają wcześniejsze rozmowy bez tworzenia kopii. | Przejście do innej rozmowy po powrocie czyści historię do przodu. Nieodwracalnie usunięte ID nie otwiera pustej rozmowy. |
| WIN-105 | Pusta rozmowa ma centralny edytor, nazwę projektu i tytuł sesji. Po rozpoczęciu wymiany edytor przechodzi pod historię. | Przy braku dostawcy użytkownik widzi przyczynę, może napisać szkic, zainstalować lub wybrać agenta i ponowić próbę bez utraty treści. |
| WIN-106 | Różnica marki ogranicza się do nazwy i ikony. Wygląd bez submodułu nie zależy od ikon prywatnych. | Niewymagany plik submodułu nie może trafić do publicznego dokumentu lub testu obrazu. |
| WIN-107 | Kliknięcie pełnego dostępu i komenda /permissions wymagają osobnego potwierdzenia. Adapter przyjmie tylko aktualnie dostępną opcję. | Wysłanie samej wartości bez potwierdzenia, próba poza limitem hosta lub wybranie trybu w trakcie tury pozostawia poprzedni stan. Model o tej samej nazwie nie jest trybem uprawnień. |
| WIN-108 | Bezwzględna ścieżka wklejona do rozmowy pozostaje treścią wiadomości. | /usr/bin/test nie jest komendą. /help, /history i dynamiczne komendy pozostają lokalne dla klienta. |
| WIN-109 | /back wraca do sesji zlecającej. /detach odłącza klienta okna od serwera. | Brak rodzica zwraca przyczynę. Odłączenie nie może zabić serwera, obcej sesji ani zniszczyć szkicu. |

## Regresje po próbach na Studio

* Przy 720 × 620 dotknięcie Wstecz lub Dalej w szufladzie wątków ma odsłonić wybraną rozmowę i przywrócić edycję, wraz z jej własnym tekstem. Przycisk pozostaje nieaktywny na końcu historii. W paczce nav10 po powrocie z nowego workspace zasłona nadal blokowała szkic.
* CFG-19. W zestawie z prywatnego submodułu także ikony głównego paska, historii, menu wątku, operacji na projektach i pola wiadomości mają pochodzić z Iconly Pro. Identyfikator zestawu ma odpowiadać rzeczywistej masce. Brak submodułu ma przełączać cały zestaw na Lucide, bez pustych miejsc i bez zmiany wymiarów elementów sterujących. Kształty i grubość linii Iconly to zamierzona różnica względem Lucide w 6517.
* SES-03. Aktywna sesja CLI uruchomiona z `--no-session` ma działać w wielu oknach w czasie życia procesu bez lokalnego zapisu treści, nazwy, identyfikatora CLI, szkicu, załączników ani historii. Przy zamykaniu i ponownym otwieraniu widoku w tym samym procesie szkic nadal jest dostępny. Kompaktowanie indeksu i zapis metadanych innego wątku nie mogą utrwalić prywatnej rozmowy. Tylko jawny eksport do wskazanego pliku może utworzyć dokument na dysku. Dane utrwalonej sesji sprzed zmiany pozostają nienaruszone.

* WIN-104. Po wyborze historii w szufladzie przy 720 × 620 można pisać bez ponownego kliknięcia. Sam Escape przywraca fokus przycisku otwierającego szufladę, jeśli nadal jest widoczny. Odtworzone w nav12 na `/clone` i `/workspace`. Po zmianie wątku mimo prawidłowej treści pole traciło fokus na rzecz `body`.
* WIN-42, WIN-43, WIN-47. Nagłówek panelu ma 52 px, przy widoku 1100 × 780 początkiem jest x=617, przy 1440 × 900 x=900. Do 980 px okno wysuwa panel jako nakładkę, przy 720 × 620 zajmuje ona ostatnie 384 px, bez zmiany zapisanego rozmiaru. Podwójne kliknięcie uchwytu przywraca 540 px na szerokim ekranie. Po zmianie rozmiaru okna obowiązuje maksymalnie 70% jego szerokości, a rozmowie pozostaje przynajmniej 360 px, gdy mieści się obok panelu. Zmiana trybu współdzielenia nie nadpisuje szerokości zapisanej dla poszczególnych sesji.
* SES-03. Zaakceptowana wiadomość prywatna zachowuje wynik również wtedy, gdy w czasie tury zmieniono załączniki w szkicu. Usunięty plik i potwierdzony upload nie zajmują limitu po zakończeniu. Plik wysyłany w tle lub wciąż obecny w szkicu pozostaje dostępny.

* CMD-48. Treść pytania `/btw` nie podlega nawet tymczasowemu zapisowi w dzienniku szkicu. Samodzielna ścieżka `/btw/example` i zwykła wiadomość o tym poleceniu nadal są zapisywane. Po wpisaniu następnego tekstu zapis wraca, z zachowaniem wersji bazowej do kontroli konfliktów.
* SES-03. Po zmianie identyfikatora wewnątrz działającego połączenia prywatnego, brak jednoznacznego potwierdzenia trybu pamięciowego zatrzymuje to połączenie przed następną wiadomością.

* WIN-42, WIN-43. Na paczce nav13 kontrola w panel-layout.e2e.ts zatrzymana przy 720 × 620. Prawy panel miał y=52 i wysokość 568. CEF pokazał, że rozmycie 18 px na rodzicu z rolą dialogu zmienia punkt odniesienia elementów fixed. Po poprawce panel powinien wypełniać całe okno również przy włączonym efekcie szkła i po ponownym przejściu z widoku szerokiego. Równolegle test navigation.e2e.ts po Escape widział fokus na body, przed ukryciem panelu na Search threads.
* WIN-45, DEV-01. Wybranie Device z menu + otwiera kartę aktywnego wątku. Ukrycie karty wstrzymuje transmisję obrazu, zamknięcie zachowuje działanie urządzenia. Powrót do zapisanego układu nie może wznawiać uprawnień urządzenia lub udostępniania obrazu.
* WIN-49, WIN-50. Nazwa pliku w karcie odpowiada bieżącemu dokumentowi. Wzmianka trafia do kompozytora właściwego wątku. Kopia w karcie pozostawia oryginalny plik i pozycję czytania. Zmiana projektu podczas otwierania nie może odczytywać tej samej ścieżki w drugim projekcie.

* OPS-08, WIN-109. Odłączenie i wznowienie nie może zgłosić ponownie tury uruchomionej przez terminal. Dla jednej wiadomości wysłanej z okna oczekujemy jednego śladu ze związaną operacją uruchomienia adaptera, bez wiadomości, odpowiedzi, nazw, ścieżek czy identyfikatorów sesji. Dla rozmowy prywatnej nie rejestrujemy również przebiegu tury. Błąd startu i anulowanie mają różne stany.

## WIN-101

Wiersze: WIN-101

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` z lokalnymi zmianami. Na Studio w `/tmp/ade-t3-6517.S7fUck/` plik `nav14/sources` wylicza SHA-256 źródeł. SHA-256 tego wykazu wynosi `d2e84bd1bb72766207e138e761205461e9308d5ec4e6d563fe402bdc657d296e`.

Wersja: Agent 0.1.138, `@rokartur/ui` 6.0.1, macOS arm64, CEF. Wzorzec to T3 Code 0.1.18-nightly.20261220.6517 (`3f4e5a218213c8885d9fe10f2c4478829385e5fc`). Obie aplikacje pracowały w pustych, oddzielnych profilach bez dostawców i projektów. Ekran startowy zbadano po wyjściu z kreatora. Pomiary tej sekcji nie dotyczą samego kreatora.

SHA-256: `b252bd4fd75bfeb7bf2a06ac5bef5fa42d84e8830068624e8dae2c70cbf60e6c` dla `nav14/dist/tauri/ADE-macos-arm64.zip`, `35b90577357a6839a22bd6dc7ced7c1447e1c850b316c42edab73084f85e4962` dla programu w środku.

Test: `ade/web/e2e/navigation.e2e.ts` w paczce, cztery scenariusze po trzy przebiegi. W `studio-nav14history.log` przeszło 12 z 12 w 21,5 s. `studio-nav14panel.log` zawiera dodatkowo 18 udanych przebiegów `ade/web/e2e/panel-layout.e2e.ts` w 43,5 s.

Kroki: Po wyświetleniu „Start without a project” ustawić widok 1100 × 780, przeciągnąć separator do x=332 i kliknąć go dwukrotnie. Zmniejszyć szerokość do 720, otworzyć listę wątków i nacisnąć Escape. Na kolejnej stronie rozpocząć rozmowę bez projektu. Za pomocą CDP odczytać współrzędne kontrolek i wykonać zrzuty po załadowaniu fontów.

Wynik: W obu oknach tytuł miał początek (504,2890625, 360) i wymiary 348,4140625 × 36, środek po zaokrągleniu x=678,5. Nagłówek miał wysokość 52 px, przycisk historii 28 × 28 przy y=12, a przycisk rozpoczęcia y=444. Pasek boczny z krawędzią miał 257 px, po przeciągnięciu 333 px, po dwukliku 257 px. Widok wąski ukrywa panel, otwiera go nad oknem i zwraca fokus przełącznikowi po Escape. Po zmianie szerokości przyciski pozostają dostępne. W panelu roboczym na szerokościach 720, 1100 i 1440 test potwierdził odpowiednio x=336, 617, 900 oraz y=0. Treść rozpoczynała się przy y=52 także na nakładce.

Porównanie: Na Studio pliki `reference-{home,scratch}-{compact,default,wide}-{light,dark}.{png,json}` i `nav14-` z tymi samymi końcówkami. Skala urządzenia 2, PNG w pikselach CSS, język en-US. Dla każdej pary `-pair.png` pokazuje oba obrazy, `-overlay.png` nakłada je po 50%, `-difference.png` pokazuje różnice. Bez masek. Pliki zawierające licencjonowane glify pozostają na Studio. Wyniki `magick compare -metric AE` znormalizowane przez narzędzie w `nav14-home-visual-counts.log`.

| Widok | Motyw | 720 × 620 | 1100 × 780 | 1440 × 900 |
|---|---|---:|---:|---:|
| Bez projektu | Jasny | 0,000450972 | 0,000584381 | 0,000386885 |
| Bez projektu | Ciemny | 0,000759649 | 0,000805166 | 0,000534213 |
| Pusta rozmowa | Jasny | 0,00181009 | 0,00131523 | 0,00116769 |
| Pusta rozmowa | Ciemny | 0,00187843 | 0,00141915 | 0,00127288 |

Różnice: Nazwa Agent zastępuje Code, a glify paska pochodzą z zestawu Iconly. Przycisk historii ma x=187,796875 wobec 187,7890625, przycisk rozpoczęcia x=647,015625 wobec 647,0078125. W obu przypadkach różnica odpowiada 1/128 px na krawędzi. Wybór uprawnień pustej rozmowy bez podłączonego dostawcy nie obiecuje pełnego dostępu. Ocena WIN-101 dotyczy układu i obsługi pustego okna. Sam wynik AE nie rozstrzyga o gotowości rozmowy, dostawców ani aplikacji na innym systemie.

## Kontrole ikon i historii przed następną paczką

Submoduł `ade/assets/iconly` wskazuje na `rokartur/icons` przy `e6bd1bc567e0e42f2a71641daa9bb56f90afb799`. Test `ade/web/src/icons.test.ts` najpierw wykazał, że 38 ról paska bezwarunkowo korzystało z Lucide. Po zmianie `studio-icons-green.log` potwierdza przejście testu. W kontroli zawartości wynikowych zasobów Vite `studio-icons14-verify.log` wykryto wszystkie 127 różnych kształtów Iconly w wariancie prywatnym. W wariancie bez submodułu wykryto 130 ze 130 kształtów Lucide i zero z zestawu prywatnego. Oddzielnie pozostaje uruchomienie pełnej paczki bez submodułu.

W historii sprawdzono powrót ze szkicem, przejście do przodu, odcięcie poprzedniej gałęzi po wyborze nowej sesji i przywrócenie edytora z wąskiej szuflady. `navigation.test.ts` dodatkowo pomija usunięty identyfikator. `nav15-terminal-keys-red.log` wykazał, że skróty historii łapały także klawisze w terminalu. Po związaniu obu komend z kontekstem `!Terminal` w `nav15-terminal-keys-green.log` przeszło 16 testów z dwóch plików. Następny krok obejmuje ponowną próbę w paczce po zmianach menu.

* WIN-41, WIN-46, WIN-49..55. Shift+klik wybiera ciągły zakres od widocznej karty bez przełączania na koniec zaznaczenia. Usunięcie grupy dotyczy tylko właściwych kart i jednego panelu. Cofnięcie w odwrotnej kolejności nie wznawia zakończonych procesów, nie przeskakuje do obcej ścieżki i pomija już otwartą kopię. Karty główne zostają po skrócie zamykania, również przy zaznaczeniu mieszanym. Plik po usunięciu na dysku pokazuje przy ponownym otwarciu błąd we właściwej sesji. Wyłączenie potwierdzenia zamykania terminala ma dotyczyć wyłącznie terminali i zachować ustawienia innych użytkowników. Wstrzymanie grupy z działającym procesem nie zamyka żadnego pliku przed zgodą.
* DEV-01. Gdy widać kartę urządzenia i jej narzędzia, drzewo dostępności ma zawierać tylko jeden region o nazwie „Device”. W nav15 zewnętrzna sekcja grupy powtarzała nazwę regionu narzędzi. Wypięcie podglądu nie może pozostawić pustej karty ani wznawiać urządzenia po zamknięciu.
