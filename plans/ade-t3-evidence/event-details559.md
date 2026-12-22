# Hooki, powiadomienia i stan sesji

Wiersze: EVT-04, EVT-10, EVT-12, EVT-15
Data: 2026-12-22
Rewizja: ADE 0.1.138, Agent CLI 0.1.142, Studio, macOS ARM64.

Test: W katalogu `/tmp/ade-622-47a0` na Studio przeszło 85/85 testów CLI (`evtmorecli559/window.log`), 48/48 testów ade-core (`evtmorecore559.log`), 2/2 testy Tauri obejmujące reguły powiadomień i zgodność typów (`evtmorebind559.log`). Vitest zaliczył 73/73 próby z plików thread, transcript-model i media (`win559/evt-fix-vitest.log`). TypeScript zakończył się kodem 0 po uwzględnieniu aktualnych testów skrótów z głównego katalogu.

Wynik: Wersja JumpNav559 przeszła 5/5 prób zmiany sesji (`win559/evt-12.log`). Pierwsze uruchomienie grupy na EventNav559 dało 11/12 (`win559/evt-more-app.log`). Warunek ukrywania stopki po odpowiedzi bez narzędzi obejmował także sesje z pełnym pomiarem czasu CLI. Ograniczono go do sesji bez tego pomiaru.

Na podpisanej wersji SearchNav559 po korekcie przeszło 7/7 testów w 36,3 s (`win559/evt-more-final.log`). Polecenie `bunx playwright test e2e/serve-event-details.e2e.ts e2e/serve-model-keys.e2e.ts e2e/transcript.e2e.ts -g 'EVT-10|EVT-15|EVT-04|EVT-08' --timeout 80000` korzystało z lokalnego serwera testowego modelu i odrębnych katalogów danych.

## EVT-04

Wynik: Próby w serve-event-details i serve-controls używają działającego CLI oraz tymczasowego repozytorium i pliku .agents/edit-hooks.json. Niezaufany projekt pominął polecenie zarówno po odmowie zaufania przy starcie, jak i gdy konfiguracja pojawiła się dopiero po uruchomieniu. Pierwszą próbę tego drugiego przypadku skorygowano, ponieważ obecność konfiguracji przy starcie wymaga odpowiedzi na pytanie o zaufanie przed pierwszą turą. W projekcie zaufanym tryb ask wymagał osobnej zgody na polecenie onStop po zatwierdzeniu Write. Przed zgodą plik kontrolny nie istniał. Po niej okno pokazało etykietę polecenia, a plik zawierał jeden wpis. Kolejny hook zakończył się błędem. Wiersz pokazał jego wyjście kolorem błędu i następne żądanie modelu zawierało to samo wyjście.

## EVT-08

Wynik: Dwa wywołania PushNotification w prawdziwej sesji dały jedną sekwencję systemowego powiadomienia OSC 777 w terminalu testowym. W pierwszej próbie terminal był na pierwszym planie, w drugiej w tle. Dodatkowe zdarzenie okna nie pojawiło się w historii. Próby Rust objęły wskazanie okna wysyłającego polecenie, pominięcie obserwatora i ponownego odtworzenia oraz odrzucanie powiadomień z sesji prywatnych, zarządzanych, zdalnych i rozłączonych.

Okno korzysta z kanału ukończonych zadań w ustawieniach ADE, wraz z wyciszeniem projektu. Tytuł i cel kliknięcia wynikają z lokalnego rekordu sesji. Testy obejmują dostarczenie żądania do klienta i zasady dopuszczania powiadomień. Nie potwierdzają fizycznego wyświetlenia banera przez Centrum powiadomień macOS, które ma osobne zgody i tryby skupienia.

## EVT-10

Wynik: Test rzeczywistej sesji wysyła 123 nowe tokeny wejściowe, 40 odczytanych z pamięci podręcznej i 20 zapisanych do niej. Model zwraca 10 tokenów. Stopka pokazuje 123 na wejściu i 10 na wyjściu, bez przycisku rozwijania pustej listy. Zapis użycia zachowuje wszystkie 193 tokeny. Czas sesji obejmuje wcześniejsze tury i jest większy od czasu tej tury. Osobne odpowiedzi sprawdzają limit tokenów i odmowę. Zatrzymanie przez użytkownika ma własny komunikat. Próba z zapisanym stanem aborted sprawdza przerwanie przez zamknięcie aplikacji. Dotychczasowe próby CHAT-57 i JRN-07 przeszły razem z kontrolą kosztów, /usage i prezentacji starszych sesji.

## EVT-12

Wynik: Próby serve-commands, serve-fresh, serve-panels i serve-worktrees porównują id serwera, indeks ADE, pliki JSONL i aktualny wątek w oknie. Import poprawnego pliku otworzył nowy wątek. Anulowanie, uszkodzony plik i powtórzone id nie zmieniły sesji. Po /clear nowa wiadomość z załącznikiem trafiła tylko do nowej sesji. Klonowanie przy szerokości 720 i 1100 px pozostawiło pierwowzór bez zmian. Przełączenie gałęzi w tym samym katalogu zachowało id, przejście do innego worktree zmieniło id i katalog, a powrót z terminala zaktualizował widok ADE.

## EVT-15

Wynik: Próba KEY-08 używa odczytu dwóch obrazów PNG ze schowka testowego. Po wysłaniu wiersz użytkownika wyświetlił podpisy [Image #1] i [Image #2] pod wiadomością. Serwer testowy odebrał dokładnie dwa bloki obrazu. Osobna próba z zapisaną wiadomością z terminala i zwykłym plikiem notes.txt potwierdziła zachowanie numeru [Image #2] po usunięciu wcześniejszego obrazu.

## Wersje użyte w próbach

Sumy SHA-256 plików wykonywalnych na Studio

- evtmorecli559/cli/target/debug/agent `27fee52467e6337799ac7a18e1e7b139da4a201a3997a1bc0b8ceb08150156fc`
- JumpNav559.app `ec8e6941112dbd32de1b8e675977cc443437c2bca829d2e8fd41c2662ccf47d7`
- EventNav559.app `6c5555369c0552a0796d115ee8ed12ae14a729b6a82473b452d17ae804ec80f3`
- SearchNav559.app `30da36ac39fea440abe9aa241acbc70bad0f5f5e3b3247c68fcdcce1cb0bc9f7`
