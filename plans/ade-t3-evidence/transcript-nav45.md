# Porównanie transkryptu na Studio, 21 grudnia 2026

Wiersze: CHAT-52, CHAT-54, CHAT-57, CHAT-58, CHAT-59, CHAT-61, WIN-01, WIN-04, WIN-05, WIN-06, WIN-12, WIN-14, CHAT-45, CHAT-55, CHAT-60, CHAT-48, CHAT-77, WIN-02, CHAT-66, CHAT-69, CHAT-72, WIN-16, WIN-15, WIN-18, WIN-19, WIN-21, WIN-22, CHAT-83, CHAT-84, CHAT-71, CHAT-70, CHAT-46, CHAT-47, CHAT-50, CHAT-65, CHAT-05, CHAT-85, WIN-17, CHAT-04, GIT-01

Data: 2026-12-21

Test: Playwright na paczkach macOS i Linux ARM64 z izolowanymi profilami, Vitest dla modelu i testy Rust uruchomione na Studio. Numery linii odnoszą się do testów z chwili uruchomienia.

Wynik: w nav48-accept.log przeszło 13/13 prób, w nav48-linux.log 35/37, w tym 21/21 transkryptu. Pozostałe serie i niepowodzenia opisano poniżej. WIN-07 i WIN-13 pozostają otwarte.

Rewizja: Wzorzec T3 Code Nightly 0.1.18-nightly.20261220.6517. [Pomiary wzorca i zestawienie elementów](transcript.md#L14). Aplikacja ADE 0.1.138, UI 6.0.1, baza 0f671972cccd99a23e75447e19194781da4b5e05 z lokalnymi zmianami. [Sumy paczek i ograniczenia](../ade-t3-stan-2026-12-21.md#paczki-testowe).

## macOS ARM64, paczka nav42

Trzy osobne przebiegi Playwright przez CDP na izolowanych katalogach domowych. W nav45-transcript.log przeszło 13/13, w nav45-thread.log 7/7 i w nav45-clock.log 2/2. Testy są w [transcript.e2e.ts](../../ade/web/e2e/transcript.e2e.ts) oraz [thread.e2e.ts](../../ade/web/e2e/thread.e2e.ts). Powtórki dotyczą części tych samych wymagań.

- CHAT-52. Open diff otworzył /changes na query.sql i pokazał aktualną linię. Po usunięciu draft.md widok Recorded change pokazał treść zapisaną w rozmowie z wyjaśnieniem, dlaczego pliku nie ma w bieżącym zestawie. Zamknięcie usunęło widok.
- CHAT-54. W zwiniętej turze sprawdzono kolejność separatora wznowienia, promptu, nagłówka, komunikatu, separatora kompakcji i odpowiedzi. Retry na błędzie ostatniej tury ponowiło prompt bez przepisywania go i usunęło akcję. Zamknięcie banera pozostawiło błąd w historii.
- CHAT-57. Podczas transmisji potwierdzono zmieniający się czas Working for. Po końcu sprawdzono zwinięcie do promptu, Worked for i wyniku oraz rozwijanie narzędzi. Przerwana tura zachowała treść sprzed zatrzymania i własną etykietę.
- CHAT-58. Po 1000 parach wiadomości zmierzono identyczną współrzędną Y przycisku przed rozwinięciem, po rozwinięciu i po zwinięciu. Po ruchu kółkiem w drugiej próbie dopisanie ponad 200 znaków nie zmieniło pozycji. Po kliknięciu Scroll to bottom odległość od końca była mniejsza niż 32 px także po zakończeniu.
- CHAT-59. Przy 2000 wierszach DOM zawierał mniej niż 60. Cmd+F dotarło z końca do odpowiedzi 0, Enter do 500, Shift+Enter z powrotem. Esc usunęło oba wyróżnienia. Wyszukiwana jest cała historia w pamięci, łącznie z niewyrenderowanymi rekordami. Osobne próby [pozycji w jednym wierszu](../../ade/web/src/thread.test.ts#L123) i [pomijania ukrytych narzędzi](../../ade/web/src/transcript-model.test.ts#L181) przeszły w Vitest.
- CHAT-61. Sprawdzono ruch znacznika po opuszczeniu rozmowy oraz brak znacznika w nowym wątku przy pierwszej odpowiedzi i po ponownym otwarciu.

W tej samej serii potwierdzono geometrię banera błędu i jego zamknięcie. CHAT-62 pozostaje otwarte, bo nad kompozytorem brakuje pełnych informacji o pracy w tle, celu i oczekiwaniu na użytkownika z ThreadNow.

## Menu natywne i wybór frontendu

Na macOS ARM64 nav45 przebieg nav45-desktop.log dał 7/8. [Menu okna](../../ade/web/e2e/desktop.e2e.ts#L132) i [własny frontend](../../ade/web/e2e/desktop-frontend.e2e.ts#L90) porównano z [kontraktem i wzorcem](desktop.md). W nav45-rust.log przeszło 6/6 testów desktop::menu::tests, w tym szablony dla trzech systemów i odczyt akceleratorów. Próby na macOS nie potwierdzają działania okien na Windows ani Linuksie.

- WIN-01. Odczyt menu z aplikacji zgadzał się z oczekiwaną listą i kolejnością macOS. Otworzono Settings i ekran About z Check for Updates z lokalnym katalogiem wydań.
- WIN-04. Cmd+W zamknęło kartę przeglądarki. Cztery dalsze naciśnięcia pozostawiły działające okno i tę samą liczbę stron. W tej kompilacji narzędzia deweloperskie są niedostępne i nie pojawiła się akcja ich zamykania.
- WIN-05, WIN-06. Sprawdzono półkroki, reset, dodatkowe klawisze, granice i skalę po restarcie. Strona wewnątrz zachowała rozmiar przy powiększeniu okna. Jej własny skrót pokazał 110% bez zmiany skali okna.
- WIN-12, WIN-14. Katalog bez index.html został odrzucony. Po akceptacji katalogu z plikiem wybór przetrwał restart. Zatrzymanie lokalnego serwera zostawiło stronę w oknie. Powrót tego samego serwera odświeżył ją, a zmiana tożsamości pod tym samym adresem wymagała ponownego potwierdzenia.
- WIN-13. Przy braku index.html w czasie ponowienia Rust zwrócił unavailable, ale widok nie pokazał komunikatu. Powtórki nav45-frontend-repeat.log dały trzy identyczne błędy na linii 233. Drugi scenariusz, z brakiem katalogu już przy uruchomieniu, przeszedł.

Paczka diagnostyczna nav45 miała SHA-256 16487e202f116c722a1a247289cb4d9541016f4c2d0bfa43869bee99d64d87ac. Oddzielny test matematyki w nav45-math.log wykazał brak wzorów mimo zapisanego ustawienia. Widok wątku czytał tylko ustawienie narzędzi projektu.

## Ustawienia transkryptu w nav46

MacOS ARM64, nav46 o SHA-256 559e6a4b575251a4c6d0251bf86dfb1717c5195bdae3705edd37e9e89df6d08f. W nav46-preferences.log przeszła próba interfejsu ustawień z settings-browser.pw.ts dla kart Chat, Threads i Appearance. Po podłączeniu preferencji z urządzenia w ThreadView wykonano dodatkowe próby na zbudowanym programie.

- CHAT-45. W nav46-math.log przy trybie całej odpowiedzi zmieniono ustawienie na akapity podczas pierwszej tury. Po dwóch sekundach odpowiedź wciąż była ukryta. Po zakończeniu dotarł fragment 99. W drugiej turze widoczny był już cały pierwszy akapit, zanim dotarł fragment 99. Testy modelu sprawdzają także niepełny akapit.
- CHAT-55. W nav46-open.log po przeładowaniu ostatni prompt był widoczny zamiast końca długiej odpowiedzi. Po przełączeniu na historię bez wiadomości użytkownika widoczny był koniec. Pierwsza próba oczekiwała samodzielnego elementu dla akapitu 89. W drzewie dostępności znajdował się z akapitem 88, więc test sprawdza końcówkę tekstu.
- CHAT-60. W nav45-transcript.log przy 30 turach potwierdzono wybór pierwszej tury, stan nieaktywny Previous i oba kierunki ruchu. W nav45-thread.log kliknięcie i przeciągnięcie przenosiły widok między odległymi pozycjami. W nav46-debug2.log przy jednym prompcie nawigacja Turns nie była widoczna.

W nav46-math.log próba łącząca ceny z matematyką nie przeszła. Parser uznawał otwarcie pierwszej ceny i zamknięcie wzoru za parę. Próba diagnostyczna nav46-debug2.log z cenami w osobnym akapicie wykazała, że ładowanie fontów, renderowanie, zachowanie źródła błędnego wzoru i kopiowanie TeX-u działają. Przywrócono pojedynczy akapit do testu i poprawiono parser.

## Powtórki na Studio, nav47 i nav48

- CHAT-48. Na macOS w nav48-accept.log przeszło 13/13 prób. W transcript.e2e.ts:760 przed włączeniem opcji wzory zostały tekstem. Po włączeniu w jednym akapicie zostały obie ceny i wyrenderował się wzór pola koła. Pięć poprawnych wzorów dało pięć elementów KaTeX, w tym trzy blokowe. Załadowano lokalny font, błędna komenda pozostała tekstem. Zdarzenie copy z testowym DataTransfer zwróciło oryginalny TeX z ogranicznikami. Przypadek cen jest też w transcript-math.test.ts. W nav48-check.log przeszło 2610 testów frontendu.
- CHAT-77. W thread.test.ts:174 sprawdzono treść send_to_user przy aktywnej turze i po odtworzeniu historii. Test z linii 202 sprawdza opóźnienie i błąd. W nav45-transcript.log transcript.e2e.ts:137 potwierdził pogrubienie słowa Shipped w osobnym wierszu po obu otwarciach aplikacji.
- WIN-02. Na Linuksie ARM64 w nav47-linux2.log desktop.e2e.ts:376 policzył otwarcia menu. Dwa samotne Alt dały dwa żądania. Skrót z literą, drugi modyfikator, kliknięcie i utrata fokusu nie zwiększyły licznika. Test korzysta z kontrolki platformy i licznika żądań w procesie aplikacji.
- W tej samej serii na Linuksie przeszło 5/8. Nie załadował się pierwszy dokument w WIN-13. Migawka poprzedza poprawkę parsera CHAT-48 i selektora CHAT-55. Na macOS nav48 przeszły wszystkie trzy przypadki, w tym ponowienie po utracie index.html.

## Rozmowy poboczne, forki i CLI

Paczka macOS nav48. Źródła prób to [side-chat-ui](../../ade/web/e2e/side-chat-ui.e2e.ts), [side-chat](../../ade/web/e2e/side-chat.e2e.ts) i [desktop](../../ade/web/e2e/desktop.e2e.ts). Log na Studio nav48-side.log.

- CHAT-66. Próby UI z linii 389, 897 i 942. Cytat znalazł się w polu, historia pozostała bez nowej tury. Akcja była ukryta podczas konfiguracji worktree. Pojawiła się po powodzeniu oraz po decyzji o kontynuacji bez skryptu.
- CHAT-69. Próby UI 582 i 774 oraz IPC 228 i 381. Porównano historię do wskazanej odpowiedzi, katalog i commit nowego worktree oraz treść przekazanego podsumowania. Sprawdzono błąd podsumowania, brak kolejnej sesji i zachowanie źródła.
- CHAT-72. Próby UI 389 i 652. Sprawdzono miejsce otwarcia w obu ustawieniach, kliknięcie z modyfikatorem i środkowym przyciskiem, powrót przez Context from oraz niezmienność położenia już otwartego panelu.
- WIN-16. W desktop.e2e.ts:476 usunięto własne dowiązanie. Plik startowy i program uruchamiający pozostały. Zajęta pierwsza ścieżka dała instalację w drugiej. Gdy zajęte były obie, aplikacja wskazała konflikt. Sprawdzono zachowanie cudzych plików w izolowanym katalogu domowym.

## Obsługa linków i uruchamianie poleceń

W nav49-links.log na Studio, macOS nav48, 12/13 prób. Jedyny błąd dotyczył pozostawionego gniazda po zakończeniu procesu (WIN-17). [Próby uruchamiania](../../ade/web/e2e/desktop-links.e2e.ts) i [testy granic](../../ade/web/src/desktop-prompt-link.test.ts).

- WIN-15. Po instalacji i Add to PATH test z desktop.e2e.ts:476 uruchomił nowy proces interaktywnego zsh w testowym HOME z minimalną ścieżką. Polecenie agent zwróciło wersję dołączonego programu testowego. W nav48-side.log wcześniejsza instalacja w PATH pozostawała jedyna.
- WIN-18. W nav49-rust.log przeszło 13/13 testów desktop::control. Dla SSH_CONNECTION i SSH_TTY klient odmówił otwarcia. Odrzucił także uprawnienia 0750, 0705, 0701 i 0770 oraz niewłaściwego właściciela. Żadne z tych żądań nie dotarło do aplikacji.
- WIN-19, WIN-21. Linie 107 i 124. Sprawdzono zarówno argumenty startowe, jak i kolejne uruchomienia przy otwartym oknie. Przed gotowością obszaru pracy nie powstała sesja ani dodatkowe okno. Po powrocie do obszaru pracy szkice miały właściwą kolejność i kolejka została opróżniona.
- WIN-22, CHAT-84. Linie 190 i 245. Trzy ukryte znaki zniknęły z ostrzeżeniem. Link z samymi znakami niewidocznymi, błędne adresy i nieobsługiwane hosty repozytorium i PR zostały odrzucone. Zachowano otwartą sesję, listę i zawartość pola.
- CHAT-83. Linie 159, 290, 331, 377 i 429. Sprawdzono nową i istniejącą sesję, zgodę na zastąpienie szkicu, projekt, PR, dostawcę i model. Nie wysłano promptu, a HEAD, gałąź i dodatkowe przełączniki pozostały bez zmian. Test parsera dopuszcza 8000 znaków i odrzuca 8001.
- CHAT-71. W nav48-side.log przeszły Context from, Add to chat, wzmianka, usuwanie pustego wątku i pozostawienie zajętego. W próbie UI 535 indeks pokazał archiwizację obu sesji, ale wiersz rodzica nadal był widoczny. Ta sama próba bez modyfikacji przeszła w nav49-links.log i trzykrotnie w nav49-sidebar.log, w tym Undo i Unarchive. Przyczyny pierwszej niestabilności nie ustalono.

## CHAT-70 na sesjach lokalnych i serwerze

W nav48-side.log na macOS przeszły próby z /side, /btw, menu + i cytatem. Sprawdzono dalszy przebieg tury i pustą kolejkę rodzica. W side-chat.e2e.ts:607 wybrany model beta przeszedł do potomka, a brak opcji po stronie drugiego agenta został zgłoszony. Na Linuksie w nav44-linux-menu.log test branches::tests::a_side_chat_copies_the_whole_conversation_beside_its_source_and_leaves_the_source_alone porównał katalog, polecenie, konto, limit acceptEdits, treść obu tur i niezmieniony stan źródła. W nav49-serve.log na macOS przeszły 4/4, w tym trzy próby z CLI i symulowanym modelem HTTP. Sprawdzono historię po skopiowaniu, odcięcie historii na odpowiedzi w worktree oraz odmowę kopiowania rozmowy bez zapisu.

## Linux ARM64 nav48

W nav48-linux.log przeszło 35/37 przypadków. Nie przeszły ładowanie pierwszego dokumentu WIN-13 i sprawdzenie etykiety załącznika WIN-07. Wszystkie 21 prób w transcript.e2e.ts przeszło, w tym ponowienia CHAT-48 i CHAT-55. Schowek w próbach kopiowania należał do sesji X11 w kontenerze.

- CHAT-46, CHAT-47. Linia 78 sprawdzała tokeny kolorowania, zmianę pre-wrap na pre, zawartość schowka bez numerów linii, tabelę, rozwinięcie szczegółów i dwa diagramy. Błędny pokazał komunikat i źródło. W transcript-markdown.test.tsx:72 sprawdzono surowy TeX komórki używany przy eksporcie.
- CHAT-50. Linia 115 potwierdziła dostępność obu sposobów otwarcia w menu i skopiowanie dokładnego URL. Kliknięcie tekstu z niedozwolonym protokołem nie zmieniło adresu ani nie otworzyło menu.
- CHAT-65. Linie 519 i 567 sprawdziły powrót do źródła, cytat w wysłanej wiadomości, przywrócenie cytatu z komentarzem po wycięciu i wklejeniu oraz zachowanie po odłożeniu i przywróceniu szkicu.

## Ponowienia na paczce Linux nav48

Zmieniono wyłącznie testy w eksperymencie nav48-batch.diff. W nav49-linux-retry.log przeszły 3/3, w tym ponowienie kontroli SESO-06 i BAR-06. W nav49-linux-paste.log przeszły 2/2 próby po wskazaniu aktualnej linii scenariusza.

- CHAT-05. Próba desktop.e2e.ts:320 użyła testowych zdarzeń wklejania. Po Paste as Text pole zachowało długi blok, bez załącznika. Po zwykłym wklejeniu tego samego tekstu powstał dokładnie jeden gotowy plik pasted-text.txt. Sprawdzono jego treść na dysku i puste pole. Pierwszy test szukał dawnej nazwy i komunikatu. W composer-limits.test.ts sprawdzono 32 KiB w znakach i bajtach, przekroczenie limitu całej wiadomości i wyczerpanie limitu plików.
- CHAT-85. W desktop-links.e2e.ts:476 porównano link podstawowy oraz link z repozytorium, dostawcą i modelem. Ctrl+Shift+C skopiowało odnośnik sesji, a po przypisaniu PR jego URL. Sprawdzono ponowne otwarcie obu rodzajów odnośnika bez wysyłania.

## WIN-17 i zamykanie procesu

W nav49-links.log klient otworzył oba katalogi, lecz po zakończeniu aplikacji pozostało gniazdo. Na Uniksie oczekiwanie na zdarzenia było realizowane cyklicznie. Proces kończył się, zanim wątek usunął plik. Server::drop budzi teraz wątek nasłuchujący i czeka na zakończenie sprzątania z kontrolą inode. Druga instancja zachowuje przejęte gniazdo. W nav49-rust.log przeszły formatowanie, 13 testów modułu control i Clippy ze wszystkimi celami dla ade-tauri. Test klienta sprawdza niedostępność aplikacji, odpowiedź na przekroczenie czasu i wartość limitu 17 s. W nav49-socket.log na macOS nav49 na trzech świeżych profilach z rzędu otwarto projekt, ponowiono wybór bez duplikacji, sprawdzono opóźnienie do gotowości strony i po wyjściu potwierdzono brak pliku gniazda. Również w nav49-accept.log próba 575 przeszła.

## CHAT-04 — granica długości wiadomości

Na macOS w nav50-length.log paczka nav49 przyjęła cytat z odpowiedzi, a następnie komentarz do łącznej długości 120 000 znaków. Po dopisaniu znaku pojawiło się ostrzeżenie o przekroczeniu o jeden znak. Enter zachował pełną treść, usunięcie znaku wycofało ostrzeżenie. Po zamknięciu w historii nadal był tylko pierwotny prompt. Pierwsza próba w nav50-limits.log oczekiwała chipa także przy 120 000 znaków. Edytor wyświetla szkice powyżej 20 000 jako zwykły tekst. Sprawdzono chip przed dopisaniem komentarza i cały zapis cytatu wraz z komentarzem po zmianie.

## GIT-01 — nieudana konfiguracja worktree

[Test tworzenia worktree](../../ade/web/e2e/sidebar.e2e.ts#L185) na macOS ARM64. W nav49-project-retry.log przeszła próba zwykłego logu. Po dodaniu 9000 cyfr przed dwoma komunikatami kod wyjścia 17 zniknął w nav50-limits.log. W [obsłudze zdarzenia SetupFailed](../../ade/tauri/src/ipc.rs#L412) wykorzystano oddzielny kod wyjścia lub sygnał. Nie dołączamy ponownie całego logu do komunikatu o błędzie.

W nav51-accept.log próba 7/9 potwierdziła po zgodzie na skrypt i ponownie po restarcie kod 17, before-output, details-on-stderr i informację o pominięciu początku. W nav51-block.log w obu powtórkach przy widocznym Continue without setup próba wysłania przez send_prompt została odrzucona z powodu błędu konfiguracji. Tekst szkicu pozostał w polu wiadomości. W nav51-rust.log przeszło 9/9 testów IPC i Clippy.
