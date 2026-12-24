# Kompozytor i przechodzenie między wątkami

Wiersze: CHAT-01, CHAT-02, CHAT-03, CHAT-06, CHAT-07, CHAT-09, CHAT-11, CHAT-15, CHAT-16, CHAT-17, CHAT-18, CHAT-22, CHAT-23, CHAT-24, CHAT-31, CHAT-38, CHAT-44, CHAT-53, CHAT-25, CHAT-29, CHAT-67, CHAT-33, CHAT-32, CHAT-26, CHAT-43, CHAT-91, CHAT-49, CHAT-64, CHAT-63
Data: 2026-12-21
Rewizja: Studio, macOS ARM64, ADE 0.1.138. SHA-256 programu Chat559.app/Contents/MacOS/ade-tauri wynosi `f03d87f7a8837dbf83c2f33ced1b7c698d3d7eac6cbecff0b01d0918642f4ef2`. Testy korzystają z wbudowanego adaptera testowego ACP i osobnych profili.
Test: W katalogu ade/web uruchomiono `bun run e2e e2e/thread.e2e.ts` z filtrem nazw poszczególnych przypadków.
Wynik: W dzienniku Studio `/tmp/ade-622-47a0/chat559/after/log` przeszły CHAT-02 i CHAT-16. W `third/log` przeszły 3/3 próby dla CHAT-03 i CHAT-15 po skorygowaniu selektorów dla wybranej opcji oraz zwiniętej grupy Working.

- CHAT-02. Wybór Rust, wcięcie i cofnięcie wcięcia pozostawiają właściwą zawartość pola. Zarówno dwie puste linie, jak i Enter za zamykającym znacznikiem wychodzą z bloku. Liczba wysłanych wiadomości pozostaje zerowa.
- CHAT-03. Enter, Shift+Enter, tryb wymagający modyfikatora jedynie w wiadomościach wielowierszowych i tryb zawsze wymagający modyfikatora. Ustawienie przetrwało restart. Zdarzenie Enter podczas kompozycji IME pozostawiło tekst w polu.
- CHAT-15. Po wysłaniu w tle nowa sesja używa tego samego katalogu roboczego i projektu. Git potwierdził gałąź pear w dodatkowym worktree. Powrót do oryginalnej sesji pokazał wysłany prompt i aktywny przycisk Stop. Powtórzono ze skrótem wymagającym Shift.
- CHAT-16. Po wysłaniu z pierwszej rozmowy otwiera się druga, a z ostatniej nowa. Osobny skrót z Alt tworzy nową sesję także z pierwszej rozmowy. Sprawdzono zapis obu wiadomości w dziennikach właściwych rozmów.

W kolejnej paczce Window559.app (SHA-256 pliku wykonywalnego `9fd0d5dcdf926ffe4e135ede524e84429be70ef6c6742cb07eaff3c87d52ce78`) przeszły 2/2 przypadki z filtrem `CHAT-01|CHAT-31`, dziennik `window/log`.

- CHAT-01. Sprawdzono warstwę formatowania list, cytatu, nagłówka, separatora i bloku kodu. Wyłączenie formatowania usuwa warstwę podglądu. Tekst pola i cały zapis zdarzenia użytkownika w historii zachowują znaki Markdown oraz podziały wierszy.
- CHAT-31. Odczytano oba załączniki z magazynu po wysłaniu. Obraz PNG 2400 × 600 miał 2000 × 500 po przeskalowaniu. Po wyłączeniu opcji zawartość pliku była identyczna bajt po bajcie z oryginałem.

W paczce More559.app (SHA-256 pliku wykonywalnego `3840b4ab7fc58b6ced990fbb52b7172a6fd5ded07907d6ef0a6245875166ef8c`) przeszły próby `thread.e2e.ts -g CHAT-22` oraz `question.e2e.ts -g 'CHAT-38|CHAT-44'`. Dzienniki `slash/log` i `questions/log` zawierają odpowiednio 1/1 i 2/2.

- CHAT-22. W pierwszej linii obok siebie są komenda dostawcy i umiejętność. Po tekście w nowej linii znikają komendy dostawcy, ale pozostają umiejętności i wybór modelu. Po wyborze sprawdzono dokładny tekst obu linii.
- CHAT-38. Odrzucenie i zamknięcie formularza zwracają odpowiednio decline i cancel. Wpisany fragment odpowiedzi nie trafił do agenta ani historii. Po ponownym uruchomieniu okna widać anulowany wpis bez formularza, a agent nadal ma tylko dwa wyniki.
- CHAT-44. Oba rodzaje pól poufnych używają pola hasła. Po wysłaniu danych testowych sprawdzono DOM, pamięć strony, zapis rozmowy z zastępnikami i wszystkie pliki profilu poza zapisem odebranym przez testowy proces ACP.

Paczka Fold559.app ma SHA-256 `dafe00672daa740e6803cfa961d20344a1aaec3864d269033ca42af53fbd574c`. W `thread.e2e.ts` przeszły 4/4 testy z filtrem `CHAT-06|CHAT-07|CHAT-17` i 1/1 z filtrem `CHAT-11` (dzienniki `folded/log`, `picker2/log`).

- CHAT-06. W oknie o szerokości 580 px przewinięcie rozmowy z 120 parami wiadomości pozostawia jednoliniowy podgląd szkicu. Kliknięcie przywraca fokus i oba końce zaznaczenia na końcu tekstu.
- CHAT-07. Po pierwszej wiadomości pasek domyślnie znika. Po włączeniu ustawienia wraca nazwa bieżącej gałęzi w projekcie Git. W zwykłym katalogu brak kontrolki gałęzi i błędu.
- CHAT-11. Przy szerokości 840 px w menu kompaktowym skróty z M, E i A wybrały odpowiednio drugi model, poziom wysiłku i tryb. Zmierzono wymiary obu przycisków (28 i 32 px) i potwierdzono niezmieniony tekst.
- CHAT-17. W `serve.e2e.ts` na More559.app z CLI ze źródeł `check559` i na Chat559.app z CLI `rerun559` opcja Queue oraz alternatywny skrót dały oczekiwaną sekwencję start, steer, koniec, start, koniec. Sprawdzono treść faktycznych żądań wysłanych do kontrolowanego serwera modelu (dzienniki `newcli/log` i `serveafter/log`). Oddzielna próba ACP w Fold559 wykazała kolejkę i komunikat o braku sterowania w locie.
- CHAT-18. Na wcześniejszej paczce kliknięcie Update dodawało szkic jako trzeci wpis. Po poprawce test potwierdza kolejność, usuwanie, zapis ostatniej pozycji przez Alt+Up, anulowanie kolejnej edycji i natychmiastowe uruchomienie najstarszej wiadomości skrótem. Poprzedni szkic pozostaje w polu, a kolejka się opróżnia.

## Schowek i menu umiejętności

Na Studio uruchomiono Menu559.app (SHA-256 pliku wykonywalnego 6e632d35617332b65b77be782fb1d61089a8137aa0417d332e90e6df63e156d0). W ade/web polecenie bun run e2e e2e/thread.e2e.ts z filtrem CHAT-09 lub CHAT-23 zaliczyło 2/2 przypadki (chat559/menu3/log).

- CHAT-09. Skrót schował i odtworzył tekst oraz załącznik. Po restarcie i pojawieniu się plakietki schowka wrócił tekst, nazwa niedostępnego pliku i obie akcje. Ponowne wybranie pliku przywróciło załącznik. Test cytatu w transcript.e2e.ts potwierdził przywrócenie chipa z komentarzem (chat559/tcopy/log). Testy composer-stash i composer-stash-store objęły limit 100 wpisów, menu wielu szkiców, zmianę hosta i wygaśnięcie dokładnie po 24 godzinach.
- CHAT-23. Ukryta umiejętność zniknęła z trzech menu. Po wyłączeniu pokazywania umiejętności w menu ukośnika nadal można było wybrać ją przez znak dolara.
- CHAT-24. Rozwinięcie lokalnego pliku z nagłówkiem YAML i końcami wierszy CRLF zachowało początek szkicu. Uszkodzenie nagłówka wywołało komunikat i pozostawiło wpisany tekst.

Dziennik /tmp/ade-622-47a0/front559.log obejmuje kontrolę typów, lint i 2655 zaliczonych testów w 211 plikach. Testy korzystały z tymczasowych profili i przygotowanej listy poleceń ACP.

## Widoczność wywołań i zapis przy zamykaniu

W powtórzeniu całej grupy wykryto, że bezpośrednia komenda testowa quit omijała zapis ostatniej zmiany szkicu w oknie. Scenariusz CHAT-09 zamyka teraz okno skrótem Cmd+Q i sprawdza kod wyjścia przed przywróceniem schowka. Na Studio w Menu559.app trzy kolejne powtórzenia CHAT-09 i CHAT-53 zakończyły się powodzeniem (6/6, chat559/zen2/log).

W CHAT-53 w trybie Zen początkowo widać tylko odpowiedź końcową. Cmd+F pokazuje i znajduje ukrytą odpowiedź pośrednią, a Escape ponownie ją ukrywa. W transcript-model.test.ts sprawdzono tryby all, failed, none i zen, zachowanie zgód, pytań i banerów błędów oraz ukrycie szczegółów narzędzi podczas wyszukiwania. Testy, lint i kontrola typów przeszły na Studio (front559-check.log, 2655/2655).

## Odnośniki w wiadomości i kopiowanie wzorów

Na Studio użyto podpisanej paczki debug Math559.app (SHA-256 pliku wykonywalnego 18decf30a005ff1990d1be430b6249c37bcfaaceb1c1ce0314e046da102b9c59). W ade/web uruchomiono bun run e2e dla plików thread.e2e.ts i transcript.e2e.ts.

- CHAT-25 i CHAT-29. Dwie próby w chat559/chips/log. Wybór pliku z menu @ utworzył chip. Kliknięcie po usunięciu pliku z katalogu projektu pokazało komunikat i zachowało szkic. W wysłanej wiadomości chip umiejętności zachował nazwę, a odnośnik do istniejącej sesji otworzył właściwy wątek. Usunięta sesja była oznaczona jako niedostępna i nie dawała się kliknąć. Przykład w kodzie nie utworzył chipa.
- CHAT-67. Trzy próby w chat559/tcopy4/log. Zaznaczenie fragmentu odpowiedzi pozwoliło skopiować tekst i rozpocząć odczyt od zaznaczonego słowa do końca odpowiedzi. Test zastępuje syntezator rejestratorem wypowiedzi. Zaznaczenie pojedynczego symbolu wewnątrz drzewa cieni KaTeX przekazało pełny TeX wzoru do zdarzenia kopiowania oraz przez przycisk Copy do schowka systemowego. Dla CHAT-68 sprawdzono tu tylko zwykłą wiadomość, bez chipów sekretów.

Pomiar częściowy CHAT-56 (Menu559.app, chat559/mixed3/log). Dla 2204 wierszy test odwiedził obraz, plan, zwijane myślenie i nagłówki Markdown, przewinął 8320 pikseli i zmierzył maksymalnie 18 wierszy w DOM. W 180 odstępach między klatkami mediana wyniosła 8,3 ms, p95 16,4 ms i maksimum 17,2 ms. Interwał grupowania zdarzeń w Rust wynosi 8 ms. Pomiar nie potwierdza stałych 8 ms na klatkę.

## Adnotacje obrazów

CHAT-33. W Draw559.app na Studio (debug, SHA-256 a91579cbc5e4a4848163b1c49b299f65452b53e3464ad6595c55b7cfbad0e330) oba scenariusze e2e/annotate.e2e.ts przeszły (chat559/draw/log). Test odczytuje piksele po narysowaniu prostokąta od prawego dolnego rogu, sprawdza jego puste wnętrze, gumkę, cofnięcie, strzałkę, tekst, zapis kopii PNG w rozmiarze źródła i zachowanie oryginału przy anulowaniu. Vitest sprawdził też odrzucanie niepoprawnego typu i nagłówka pliku (drawcheck559.log). Wybór formatu jest świadomy. Wzorzec T3 ImageAnnotationOverlay.tsx zachowuje JPEG i WebP, a kryterium CHAT-33 wymaga PNG.

## Folder lokalny

Na Studio w Drop559.app (SHA-256 pliku ade-tauri `f4c6fd38fd7f874ff9203ae70bff290d6f03a4a069a1c951be6759b2334f8ac9`) przeszły oba testy CHAT-32 z thread.e2e.ts i test CHAT-32 z remote-files.e2e.ts. Wybór folderu dodaje ścieżkę bez wysyłania zawartości. Zdalna sesja wyświetla powód odmowy bez wywoływania okna wyboru. Przeciąganie przez CDP sprawdza wariant z potwierdzeniem ścieżki w oknie wyboru, gdy przeglądarka udostępnia tylko nazwę. Nie sprawdzono fizycznego przeciągania z Findera. Logi na Studio w `/tmp/ade-622-47a0/chat559/{folder2,folderRemote2}/log`.

## Kontekst rozmów i zdarzenia ACP

W Refs559.app (SHA-256 `2e7b5f205200fd71493c58a18d1c6f5bcaa8b83f5bc1043d0ba497fceb09cc5f`) na Studio przeszły 2/2 próby z side-chat.e2e.ts i 2/2 z serve.e2e.ts. CLI 0.1.142 ma SHA-256 `9f8f83292ebb5758f8898f7b7175cc2bdb649d34cf7099b28c8f21064d2813ff`. Logi w `/tmp/ade-622-47a0/chat559/{refs1,refsServe1}/log`.

- CHAT-26. Wybór z listy po @ i upuszczenie identyfikatora tego samego wątku dodają dwie wzmianki. Proces ACP dostaje pojedynczy transkrypt w kontekście oddzielonym od wiadomości. W Rust przeszło 21/21 testów gałęzi, komunikacji i zgodności typów (`refs559-rust.log`). Test z syntetycznym celem na innym hoście sprawdził blok resource z nazwą thread-source.txt i treścią rozmowy. Nie wykonywano przesyłki do zewnętrznego dostawcy. Prywatne wątki są pomijane.
- CHAT-43. Po aktualizacji wejścia narzędzia karta pokazuje echo late-input, a selektor przechodzi z plan na ask. Testy SES-01 i SES-02 sprawdziły wspólne pytania i zgody w oknie i terminalu oraz odrzucenie spóźnionej odpowiedzi dla poprzedniego identyfikatora.

## Dokument MCP App

CHAT-91. Na Studio Media559.app (SHA-256 `ddbdd325508a8a6b0b536448bbddcbde50dcd6e872ad26fe92dec999dc526384`) odrzuciło stronę o rozmiarze 5 MiB + 1 bajt przed utworzeniem ramki, z komunikatem z tabeli. Test mcp-app.e2e.ts potwierdził lokalny serwer, losową ścieżkę, CSP, sandbox, izolację od pamięci okna i IPC oraz odpowiedź 404 po zamknięciu. Sprawdził też odmowę otwarcia linku, zgodę na wiadomość i wyjście z pełnego ekranu klawiszem Escape. Pierwsze uruchomienie drugiego przypadku przekroczyło limit zamykania CEF. Powtórzenie przeszło w 9 s. Logi w `/tmp/ade-622-47a0/chat559/{mcp1,mcp2}/log`.

## Aplikacje MCP serwerów Codeksa

CHAT-76. ADE zgłasza app-serverowi Codeksa rozszerzenie `io.modelcontextprotocol/ui` i po zakończonym wywołaniu narzędzia czyta wskazaną stronę `ui://`. Wcześniej tego nie robiło, więc strony prawdziwych serwerów w ogóle się nie pojawiały. Strona razem z wynikiem trafia do osobnego pliku, bo dziennik wątku skraca zdarzenia do 64 KiB.

Test `ade/web/e2e/mcp-app-codex.e2e.ts` korzysta z testowego app-servera Codeksa i strony o rozmiarze 200 KB. Sprawdza:

- wywołanie narzędzia tylko do odczytu bez pytania, a zmieniającego dopiero po zgodzie;
- odmowę wywołania narzędzia, którego serwer nie udostępnia aplikacji;
- odczyt zasobu serwera i zapis pliku po zgodzie (test przechwytuje samo pobranie, więc nie sprawdza zapisu na dysku);
- przekazanie kontekstu aplikacji do następnej tury;
- zatrzymanie aplikacji, która opuszcza własną stronę;
- otwarcie zapisanej strony po ponownym uruchomieniu okna.

Drugi test w tym pliku używa zainstalowanego `codex-cli` 0.179.0 i osobnego procesu serwera MCP. Prawdziwy jest serwer aplikacji Codex. Model i serwer MCP to skryptowe atrapy, więc konto nie jest potrzebne. Na macOS strona pojawiła się w rozmowie, a wywołania narzędzi, odczyt zasobu i kontekst następnej tury dotarły do serwera i modelu. Test uruchamia się tylko z `ADE_REAL_CODEX=<ścieżka do codex>`.

Wynik: 3/3 na Ubuntu ARM64 (SHA-256 `1885405838bc0f4c90d7b2848a4c898560f6fa3aa61416bfb2e8dd61f90ba52b`) i 2/2 na macOS (SHA-256 `8c1b7ba7a4afe283787ec0428819ecc0f7124c1471fd606c502465fc4b174182`). Na macOS przeszło 481 testów rdzenia. W powłoce przeszło 1545 z 1557, a pozostałe 12 dotyczyło nagrywania i zależało od sygnału SIGINT, ignorowanego w procesie uruchomionym w tle. Po powtórzeniu na pierwszym planie cała grupa `media::` przeszła 34/34. Przeszło też 2775 testów frontendu (2 pominięte), a Clippy na Linuksie nie zgłosił uwag.

Pozostałe różnice względem T3 Code:

- T3 Code obsługuje te żądania także w Claude Code od wersji 2.1.301. W ADE Claude działa przez ACP, więc aplikacja dostaje komunikat, że agent wątku nie obsługuje jej żądań.
- Kontekst przekazany przez aplikację znikał wtedy razem z procesem agenta. Od 2026-12-23 zostaje w wątku: [mcp-app-w3.md](mcp-app-w3.md#chat-76).

## Linki w rozmowie

CHAT-49. Na Studio Links559.app (SHA-256 `aec4eb7aca9cfc2cf4c1e917cd2f0f117191cd7b68ff2d28546f65f52b9cb80a`) przeszły 2/2 próby z transcript.e2e.ts, filtr CHAT-49. Testy wywołują open_link dla ścieżki względem projektu z numerem linii, folderu, pliku wykonywalnego i brakującego pliku. Zastępczy program ADE_MEDIA_TOOLS odnotował otwarcie dokumentu, pokazanie katalogu i programu w Finderze oraz przekazanie URL po kliknięciu. Brakująca ścieżka nie wywołała akcji. Kliknięcie odsyłacza do drugiego wątku otworzyło właściwą rozmowę. Sprawdzono także menu, schowek i odrzucenie linku ze skryptem. Nie uruchamiano zewnętrznych aplikacji. Log na Studio w `/tmp/ade-622-47a0/chat559/link49/log`.

## Tryb tylko do odczytu

CHAT-64. Na Studio Read559.app (SHA-256 `8d17b075f5e523d469d20630861b89ec490877de3af79c6dc3c1e04a8764dc26`) przeszły oba testy z filtrem CHAT-64. W serve.e2e.ts po odcięciu połączenia z CLI pole wiadomości znika, a pasek informuje o braku połączenia. Po wznowieniu z ostatniego numeru zdarzenia nadchodzi oczekująca prośba o zgodę, a pole zachowuje szkic „Pending local note”. W sidebar-sections.e2e.ts podgląd archiwum pokazał prompt i pasek bez edytora. Próby zapisu szkicu, wysłania, sterowania i kolejkowania zostały odrzucone. Po przywróceniu rozmowy użytkownik nadal ma szkic. W podglądzie archiwum pomijamy osadzone strony HTML i aplikacje MCP, by nie uruchamiać ich przy odczycie. Logi w `/tmp/ade-622-47a0/chat559/{read64,archive64}/log`.

## Wiadomość oczekująca na katalog roboczy

CHAT-63. Na Studio Hold559.app (SHA-256 `d524ceb173889df08c405690104c71f74a06b39f1974801df50ba0c82ce8c975`) przeszły obie próby z filtrem CHAT-63. W add-project.e2e.ts lokalny Git czekał na usunięcie blokady. Baner zapowiedział wysłanie wiadomości, w historii nie było jeszcze promptu, a po sklonowaniu powstał jeden prompt i jedna odpowiedź testowego agenta ACP. W side-chat-ui.e2e.ts proces ACP odebrał pojedynczą wiadomość po przygotowaniu worktree. Użyto kolejki okna, więc zamknięcie aplikacji nie gwarantuje zachowania kolejki. Logi w `/tmp/ade-622-47a0/chat559/{holdClone4,holdTree}/log`. W tym stanie na Studio przeszły również kontrola typów, lint i 2664 testy Vitest.
