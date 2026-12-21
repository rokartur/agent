# Sesja w oknie i terminalu

Punktem odniesienia jest T3 Code Nightly 0.1.18-nightly.20261220.6517, [3f4e5a218213c8885d9fe10f2c4478829385e5fc](https://github.com/pingdotgg/t3code/tree/3f4e5a218213c8885d9fe10f2c4478829385e5fc). Agent zaczyna od 8a40dfb044a92c9cb5c928cedbdd1c19ed1f0a3b i lokalnych zmian. Instalacja, blokada i rejestr GitHub Packages wskazują @rokartur/ui 6.0.1. Profil testowy jest oddzielony od danych użytkownika. Pierwsze okno Nightly w języku angielskim ma 1100 × 780 px CSS i skalę 2.

## Warunki przed zmianą

| ID | Sprawdzany interfejs | Oczekiwany wynik | Przypadek brzegowy |
|---|---|---|---|
| SES-02 | CLI, connect i paleta okna | Okno otwiera tę samą aktywną lub zapisaną sesję. Lista zawiera nazwę, identyfikator, folder i stan. | Sesja działająca i zapisana występuje raz. Podagent, narzędzia i treść odpowiedzi nie trafiają na listę. |
| SES-03 | Protokół, attach, IPC i rozmowa | Serwer odtwarza całą historię zamiast poprzedniej. Okno zapisuje powiązanie i szkic, serwer przechowuje wiadomości. | Zerwanie po pierwszym fragmencie odpowiedzi wznawia od ostatniego seq. Powtórzenie nie dubluje tekstu. |
| SES-04 | Protokół i widok zgód | Rozstrzygnięcie z dowolnego klienta zamyka dokładnie jedno żądanie. | Po ponownym dołączeniu nie wolno odpowiedzieć na stare żądanie. Błąd wysyłki pozwala spróbować ponownie. |
| SES-05 | Uruchamianie, cofanie i wybór modelu | Okno zmienia stan na serwerze i odbiera wynik. | Starszy serwer bez wymaganej możliwości odmawia. Nie tworzymy pustej sesji ani nie zwiększamy dostępu. |
| SES-06 | Formularze pytań | Wybór pojedynczy, wielokrotny, pole własnej odpowiedzi i odmowa wysyłają dane zgodne z CLI. | Zmiana pytania resetuje pola. Błędne dane i sekrety nie pojawiają się w historii. |
| SES-07 | Edytor i przełączanie okien | Po restarcie i zmianie sesji okno przywraca ostatni szkic. | Nieudana wysyłka pozostawia tekst i załączniki. Szkic z innej sesji nie nadpisuje bieżącego. |
| SES-08 | Nowa sesja, projekt i skrypt | Domyślny Agent uruchamia sesję w wybranym folderze. | Dotychczasowe wpisy ACP i samodzielne adaptery zachowują protokół i historię. Błąd skryptu pokazuje log i kod. |
| SES-09 | Połączenie z hostem | Dla wybranego hosta lista i wznowienie korzystają z agent connect. | Bez jawnego wyboru lokalne listowanie nie wywołuje połączeń zdalnych. Odmowa lub timeout nie tworzy lokalnej sesji. |

Na wejściu w oknie brakowało listy sesji CLI. Funkcja start_agent po błędzie wznowienia uruchamiała inną sesję. Obsługa IPC zapisywała również zdarzenia serwera do własnego logu oraz odrzucała stan łącza. Formularz akceptował tylko jeden klucz. CLI wysyła co najmniej dwa. Edytor odkładał szkic dopiero przy odmontowaniu.

## Kolejna próba

- GIT-01. Po zgodzie na skrypt, który wypisze dwa wiersze i zakończy się kodem 17, w oknie ma pozostać wynik obu strumieni i kod, również po restarcie. Oczekująca wiadomość nie może ruszyć po błędzie bez świadomej decyzji. Ograniczony log ma sygnalizować pominięcie początku.
- SES-10. Rozłączenie w trakcie tury ma pokazywać stan połączenia. Nowa tura nie może ponownie otworzyć wygasłego pytania, także po anulowaniu z innego klienta.
- SES-11. Import kilku tysięcy sesji ma pozostawić w DOM tylko widoczne wiersze i niewielki bufor. Filtr po ID, folderze i stanie działa także dla niewyrenderowanego wiersza, strzałki i Enter otwierają dokładnie zaznaczoną sesję. IME pozostaje w polu wyszukiwania.
- SES-12. Własny proces serwera po zamknięciu okna nie powinien zachować otwartych gniazd CEF. Deskryptor bez flagi close-on-exec w teście kontrolnym musi zniknąć po uruchomieniu programu.

- SES-13. Tylko lokalne okna main i pop-* mają dostęp do zarejestrowanych poleceń. Brak uprawnienia dla importu sesji, edytora lub przeglądu zmian ma zatrzymać test jeszcze przed E2E. Pierwsza paczka macOS w testach importu i edytora zwróciła komunikat „not allowed by ACL”.

- SES-14. Wskazówka przekazana w trakcie tury ma być widoczna po dołączeniu drugiego klienta. Powtórzenie ramki o tym samym seq nie dodaje drugiego wpisu i nie tworzy nowej tury.
- SES-15. Po wysłaniu wiadomości podczas zimnego startu ACP pasek pokazuje pracę. Stop zamyka tę turę i realizuje następny wpis z kolejki po uruchomieniu procesu. Niedostępny agent i niedozwolony tryb pozostawiają szkic. W teście thread.e2e.ts na pierwszej paczce pasek pokazywał Idle aż do rozpoczęcia protokołu.

- SES-16. Okno potwierdza odpowiedź dopiero po otrzymaniu resolved od serwera. Przerwanie między zapisem do gniazda a potwierdzeniem zwraca błąd do formularza i zwalnia rezerwację. Nie wysyła automatycznie drugi raz. Po ponownym dołączeniu tylko aktualna prośba może przyjąć odpowiedź.
- SES-17. Nieznany format historii ma wywołać czytelny błąd odczytu, bez otwierania pustej rozmowy i bez próby nadpisania pliku.
- PRV-12. W prywatnym wyniku polecenia z serwera sekrety nie mogą wystąpić w tekście, schowku, wierszach wyboru ani szkicu. Polecenie, którego argument wymagałby maskowania, nie jest oferowane do wykonania.

- PRV-13. Skrypt wypisujący testowy token i klucz wielowierszowy nie może umieścić ich wartości w zdarzeniach zadania, logu ani końcowej diagnozie błędu. Ma pozostać kod zakończenia i zwykły wiersz po kluczu.

- SES-18. Paleta w edytorze wiadomości ma pokazać po jednym prefiksie /help, /history i $skill. W drugiej paczce widoczne były //history i //help. Po przejściu między zakładkami prywatnego panelu wybrany wielowierszowy wpis wraca wyłącznie do szkicu.

## Zmiana sesji, proces i odpowiedzi prywatne

- SES-19. Panel wtyczki pojawia się wyłącznie w bieżącym zleceniu lokalnego okna. Bez udziału w historii, bez trwałych danych w indeksie i bez odtworzenia po utracie łączności. Zamknięcie lub brak zlecenia nie odtwarza poprzedniego wyboru.
- SES-20. Po potwierdzeniu /reload proces zachowuje PID, a nowa generacja wymaga pełnej historii. Nowe połączenie podaje ostatnią generację, jeżeli zna ją od serwera. Stary serwer bez tego pola pracuje jak wcześniej.
- SES-21. Gdy /handoff albo operacja w terminalu zmienia ID na tym samym połączeniu, wznowienie akceptuje tylko ID właśnie wskazane przez serwer. Połączenie nigdy nie wysyła ponownie zlecenia przy utraconym potwierdzeniu.
- SES-22. Jeśli po zapisie odpowiedzi serwer nadal wysyła ping, lecz przestaje potwierdzać zamknięcie pytania, formularz wraca do edycji z informacją o niepewnym stanie. Późniejsze potwierdzenie rozstrzyga pytanie bez ponawiania odpowiedzi.

- SES-23. Otwarcie pliku przez /memory na zaufanym hoście lokalnym pozwala zapisać tylko ten plik i tylko raz. Przy konflikcie na dysku, braku odpowiedzi lub zmianie połączenia tekst pozostaje w otwartym edytorze do skopiowania. Escape przy zmianach wymaga potwierdzenia. Odpowiedź zdalna, spóźniona lub przekazana przy innej komendzie nie otwiera pliku. Filtr wykrywający dane poufne odrzuca cały dokument, żeby zapis nigdy nie podmienił fragmentu na znacznik.

## Repozytoria, przygotowanie i wybór katalogu

- GIT-02. Zmiana trybu pracy z paska rozmowy i skrótu pozwala zobaczyć rzeczywistą gałąź i folder z wyprzedzeniem. Anulowanie pozostawia otwartą sesję, jej szkic i pliki. Nowa sesja używa wybranego źródła, nie wysyła automatycznie szkicu i zachowuje go także w pierwotnej rozmowie.
- GIT-03. Katalog zawierający kilka repozytoriów ma plan bez zapisu. Wybrane repozytoria pozostają w jednym katalogu sesji. Brak lub powtórzenie pozycji, ścieżka poza projektem lub nieznana gałąź nie mogą spowodować utworzenia części układu. Samo otwarcie lub odświeżenie nie uruchamia skryptu.
- GIT-04. Skrypty z projektu wymagają przeglądu tekstu i miejsca uruchomienia zanim otworzy się terminal. Wymiana pliku projektu unieważnia wybraną akcję. Zamknięcie okna potwierdzenia nie może utworzyć procesu.
