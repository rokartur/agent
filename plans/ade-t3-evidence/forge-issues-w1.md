# Zgłoszenia z GitHuba, GitLaba, Azure DevOps i Forgejo

Studio, macOS 27.3 ARM64, podpisany `Agent.app` (debug) 0.1.138, SHA-256 pliku `ade-tauri` `04ca2e37867eebbf07930e63b01f87e380b28cded35d054a289eafa06b75835d`. Punkt odniesienia T3 Code 3f4e5a2: `_chat.issues.tsx`, `components/issue/*`, `mcp/toolkits/issues/tools.ts`, zakres `source-control:write`. Wcześniejszy zapis dla Forgejo i linków: [forge-issues559.md](forge-issues559.md).

Co było symulowane: hosty. Zamiast `gh`, `glab`, `az` i `gt` działał nagrany klient (`ade/web/e2e/fixtures/forge-gh.rs`), który zapisuje każde wywołanie i to, co dostał na stdin albo w pliku. W teście telefonu komputer był serwerem testowym (`mobile-host.ts`), a przeglądarka Chromium w rozmiarze Pixel 7. W teście uprawnień listener był prawdziwy, na 127.0.0.1, a urządzeniem był test. Katalogi domowe były jednorazowe. Nie użyto żadnego konta i nic nie wysłano poza komputer. Odpowiedzi hostów ułożono według klientów T3 Code, a nie z nagrania prawdziwego serwera.

## FORGE-14: strona Issues, narzędzia agenta i uprawnienie urządzenia

Wiersz: FORGE-14

Data: 2026-12-24

Rewizja: 0e5d347d w CI na macOS i Ubuntu 24.04, 1bd2e805 w CI na Windows Server 2025, 94a2f350 (zawiera 60c6aeb2, 2f7a49e3, 214e2abc i 8a4c18ec) na Studio

Wynik: spełniony na macOS, Linuksie i Windows (przebiegi CI niżej). Na Studio `forge-issues.e2e.ts` 6/6, `client-access.e2e.ts` 8/8, testy telefonu 32/32, test narzędzi zgłoszeń w `agent-pull-requests.e2e.ts` przeszedł. Testy jednostkowe: ade-tauri 1667/1667, web 2927 (2 pominięte). Na wcześniejszej rewizji e0525450 `forge-issues.e2e.ts` przeszedł trzy powtórzenia (18/18). Jeszcze wcześniejszy przebieg miał jeden błąd w próbie Azure DevOps: test czytał ostatni zapis na stdin, a ponowny odczyt listy nadpisał go w tym czasie. Test szuka teraz treści wśród wszystkich zapisów kroku.

Test: `bunx playwright test forge-issues.e2e.ts client-access.e2e.ts agent-pull-requests.e2e.ts forge-watch.e2e.ts`, `bun run e2e:mobile`, `cargo test -p ade-tauri --locked` (`forge::issue_tests`, `client_access`), `ade/web/src/forge-model.test.ts`, `ade/web/src/mobile-ipc.test.ts`

Luka przed zmianą: Azure DevOps nie miało zgłoszeń wcale, strona nie miała osób przypisanych, agent umiał tylko dodać i usunąć link, a sparowane urządzenie nie mogło zapisać niczego na hoście, bo nie było na to uprawnienia.

Kroki w spakowanej aplikacji, te same dla każdego z czterech hostów. Przy każdym zapisie sprawdzono dokładnie jedno polecenie i jego treść:

1. „Show issues” pokazuje dwa zgłoszenia z autorem, osobą przypisaną i etykietą.
2. Filtr osoby i etykiety zawęża listę. Zapisany widok „Bob's bugs” przywraca oba filtry po ich zmianie.
3. „New issue” z szablonu repozytorium wypełnia tytuł, opis i etykiety, a po wysłaniu podaje adres nowego zgłoszenia. Azure DevOps nie ma szablonów, więc tytuł wpisano ręcznie.
4. W zgłoszeniu: zmiana tytułu i opisu, przypisanie i usunięcie osoby, etykieta, komentarz i reakcja na cudzy komentarz. Menu reakcji Azure DevOps nie ma Rocket i Eyes, których ten host nie zna.
5. „Close” najpierw pyta i do potwierdzenia nic nie wychodzi. Zamknięte zgłoszenie można otworzyć ponownie.
6. „Link to this session” zapisuje link w indeksie sesji, a `forge_links` podaje jego tytuł i adres.

Azure DevOps osobno: wklejony adres `_workitems/edit/9` otwiera element, a lista stanów jego typu (To Do, Doing, Done) przenosi go do „Doing”.

Agent, w tej samej aplikacji przez MCP: `list_issues`, `read_issue`, `create_issue`, `comment_on_issue`, `set_issue_state` (zamknięcie jako „Not planned”) i `link_issue`. Obce repozytorium, obcy projekt, nieznany stan i pusty tytuł są odrzucane bez wywołania hosta. `unlink_issue`, `list_thread_issues` i odświeżanie panelu po `forge-links-changed` sprawdza test „FORGE-12 FORGE-14” w `forge-watch.e2e.ts`, który przeszedł w tym samym przebiegu.

Przypadek brzegowy, zdalny zapis:

1. Urządzenie z `orchestration:read` i `orchestration:operate` czyta listę zgłoszeń, a `forge_act` i `forge_issue_create` dostają 403 z `scope: source-control:write`. Klient hosta nie został wywołany.
2. Urządzenie z `source-control:write` dodaje komentarz i tworzy zgłoszenie. Zamknięcie najpierw prosi o potwierdzenie.
3. Na telefonie z uprawnieniem działa „New issue” i komentarz. Po sparowaniu bez niego te kontrolki znikają, a ustawienia pokazują „Change pull requests and issues” wśród niedozwolonych.

Uprawnienie jest zaznaczone w oknie parowania i można je odznaczyć. Zewnętrzni agenci i połączone hosty nie mogą go dostać. Urządzenia sparowane wcześniej go nie mają i trzeba je sparować ponownie.

## Przebiegi CI

Na macOS i Ubuntu (51427270660) oraz na Windows (51465713445) przeszły w spakowanej aplikacji:

- „FORGE-14: … issues are browsed, filtered, filed, edited, commented on, closed and linked” dla GitHuba, GitLaba, Azure DevOps i Forgejo,
- „FORGE-14: an Azure DevOps work item moves to any state of its type”,
- „FORGE-14: a paired device writes to the host only with source-control:write”,
- „FORGE-14: an agent lists, reads, files, answers and closes issues of its own repository”,
- „FORGE-12 FORGE-14: the ACP adapter can only watch and link issues in its own trusted repository”,
- „FORGE-14: Forgejo issue edits use stdin and closing requires the current revision”.

Na Windows `az` był plikiem `az.cmd`, który uruchamia nagranego klienta. W przebiegu 51427270660 przeszły też tam `a_bugs_text_of_several_lines_reaches_the_batch_file_whole`, `az_runs_as_the_batch_file_its_installer_puts_on_the_path` i `microsofts_az_runs_its_own_python_in_utf8`. Testy telefonu przeszły 32/32 na Ubuntu, a `forge::issue_tests` (10) na macOS i Ubuntu.

## Poprawione po przeglądzie i próba z prawdziwymi klientami

Poprawki z 214e2abc, e0525450 i 8a4c18ec:

- Wyczyszczenie opisu w GitLabie niczego nie zmieniało, a strona mówiła „Saved the description.”: prawdziwy `glab` 1.141.0 pomija puste `--description=`. Opis idzie teraz przez API.
- Cudzy tag zaczynający się od `@` na początku listy tagów `az` odczytałby jako nazwę pliku z komputera i opublikował jego treść. Taki tag idzie na koniec listy, a gdy zostałby sam, zmiana jest odrzucana.
- Opis elementu Azure DevOps szedł w argumencie polecenia. Na Windows `az` to `az.cmd`, a Rust odmawia podania mu znaku nowej linii, więc opis z kilku linii nie dało się zapisać. Opis idzie teraz przez stdin (`--fields <pole>=@-`), a na Windows Agent uruchamia Pythona z instalacji `az` w UTF-8, tak jak T3 Code. Opis zaczynający się od `@` nie jest już odrzucany. Rozwijanie `pole=@-` potwierdzono na funkcji `_expand_file_prefixed_files` ze źródeł azure-cli 2.94.1, uruchomionej osobno. Całego polecenia `az` z tym argumentem nie uruchomiono.
- Telefon czekał na zapis 60 s, choć host może odpowiadać dłużej, więc udany zapis mógł wyglądać na błąd. Telefon i komputer czekają teraz 180 s.

`glab` 1.141.0 uruchomiono na Studio z jednorazowym katalogiem domowym przeciw lokalnemu serwerowi na 127.0.0.1. Serwer dostał oczekiwane żądania dla tworzenia zgłoszenia, zmiany tytułu, opisu (także pustego), osób i etykiet, komentarza, reakcji, zamknięcia oraz stron listy.

`az` 2.94.1 z rozszerzeniem `azure-devops` 1.0.12 uruchomiono z podstawioną warstwą sieci. Tworzenie, odczyt i zmiana elementu (tytuł zaczynający się od `@`, tagi, osoba, stan) dały oczekiwane żądania. Podstawienie nie obejmowało dwóch wstępnych odczytów rozszerzenia, więc jedenaście innych poleceń, `az repos pr` i `az devops invoke`, zapytało prawdziwy `dev.azure.com` o zmyśloną organizację `org`, z atrapą tokenu `x`. Serwer odmówił każdemu przy pierwszym odczycie. Nie wyszedł żaden zapis ani dane użytkownika. Dalsze próby szły z siecią wyłączoną przez `sandbox-exec`. Polecenia `az repos pr` i `az devops invoke` mają więc tylko dowód na nagranym kliencie.

## Znane ograniczenia

- Szablony to pliki Markdown. Formularze YAML GitHuba nie są czytane.
- Opis elementu Azure DevOps jest pokazany tak, jak go zwraca serwer, także gdy to HTML.
- `read_issue` nie zwraca `linkedPullRequests`.
- Nie wykonano próby z prawdziwym kontem na żadnym hoście.
