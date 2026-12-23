# Zgłoszenia z GitHuba, GitLaba, Azure DevOps i Forgejo

Studio, macOS 27.3 ARM64, podpisany `Agent.app` (debug) 0.1.138, SHA-256 pliku `ade-tauri` `54a750d4a9be498518794eac4f32a6b3856987c44fbb7ef43ec30a9b2ca57a3b`. Punkt odniesienia T3 Code 3f4e5a2: `_chat.issues.tsx`, `components/issue/*`, `mcp/toolkits/issues/tools.ts`, zakres `source-control:write`. Wcześniejszy zapis dla Forgejo i linków: [forge-issues559.md](forge-issues559.md).

Co było symulowane: hosty. Zamiast `gh`, `glab`, `az` i `gt` działał nagrany klient (`ade/web/e2e/fixtures/forge-gh.rs`), który zapisuje każde wywołanie i to, co dostał na stdin albo w pliku. W teście telefonu komputer był serwerem testowym (`mobile-host.ts`), a przeglądarka Chromium w rozmiarze Pixel 7. W teście uprawnień listener był prawdziwy, na 127.0.0.1, a urządzeniem był test. Katalogi domowe były jednorazowe. Nie użyto żadnego konta i nic nie wysłano poza komputer. Odpowiedzi hostów ułożono według klientów T3 Code, a nie z nagrania prawdziwego serwera.

## FORGE-14: strona Issues, narzędzia agenta i uprawnienie urządzenia

Wiersz: FORGE-14

Data: 2026-12-23

Rewizja: 2f7a49e3 (zawiera 60c6aeb2)

Wynik: spełniony. `forge-issues.e2e.ts` 6/6, `client-access.e2e.ts` 8/8, testy telefonu 32/32, test narzędzi zgłoszeń w `agent-pull-requests.e2e.ts` przeszedł. Testy jednostkowe: ade-tauri 1659/1659, web 2926 (2 pominięte).

Test: `bunx playwright test forge-issues.e2e.ts client-access.e2e.ts agent-pull-requests.e2e.ts forge-watch.e2e.ts`, `bun run e2e:mobile`, `cargo test -p ade-tauri --locked` (`forge::issue_tests`, `client_access`), `ade/web/src/forge-model.test.ts`, `ade/web/src/mobile-ipc.test.ts`

Luka przed zmianą: Azure DevOps nie miało zgłoszeń wcale, strona nie miała osób przypisanych, agent umiał tylko dodać i usunąć link, a sparowane urządzenie nie mogło zapisać niczego na hoście, bo nie było na to uprawnienia.

Kroki w spakowanej aplikacji, te same dla każdego z czterech hostów. Przy każdym zapisie sprawdzono dokładnie jedno polecenie i jego treść:

1. „Show issues” pokazuje dwa zgłoszenia z autorem, osobą przypisaną i etykietą.
2. Filtr osoby i etykiety zawęża listę. Zapisany widok „Bob's bugs” przywraca oba filtry po ich zmianie.
3. „New issue” z szablonu repozytorium wypełnia tytuł, opis i etykiety, a po wysłaniu podaje adres nowego zgłoszenia. Azure DevOps nie ma szablonów, więc tytuł wpisano ręcznie.
4. W zgłoszeniu: zmiana tytułu i opisu, przypisanie i usunięcie osoby, etykieta, komentarz i reakcja na cudzy komentarz.
5. „Close” najpierw pyta i do potwierdzenia nic nie wychodzi. Zamknięte zgłoszenie można otworzyć ponownie.
6. „Link to this session” zapisuje link w indeksie sesji, a `forge_links` podaje jego tytuł i adres.

Azure DevOps osobno: wklejony adres `_workitems/edit/9` otwiera element, a lista stanów jego typu (To Do, Doing, Done) przenosi go do „Doing”.

Agent, w tej samej aplikacji przez MCP: `list_issues`, `read_issue`, `create_issue`, `comment_on_issue`, `set_issue_state` (zamknięcie jako „Not planned”) i `link_issue`. Obce repozytorium, obcy projekt, nieznany stan i pusty tytuł są odrzucane bez wywołania hosta. `unlink_issue`, `list_thread_issues` i odświeżanie panelu po `forge-links-changed` sprawdza test „FORGE-12 FORGE-14” w `forge-watch.e2e.ts`, który przeszedł w tym samym przebiegu (15/15).

Przypadek brzegowy, zdalny zapis:

1. Urządzenie z `orchestration:read` i `orchestration:operate` czyta listę zgłoszeń, a `forge_act` i `forge_issue_create` dostają 403 z `scope: source-control:write`. Klient hosta nie został wywołany.
2. Urządzenie z `source-control:write` dodaje komentarz i tworzy zgłoszenie. Zamknięcie najpierw prosi o potwierdzenie.
3. Na telefonie z uprawnieniem działa „New issue” i komentarz. Po sparowaniu bez niego te kontrolki znikają, a ustawienia pokazują „Change pull requests and issues” wśród niedozwolonych.

Uprawnienie jest zaznaczone w oknie parowania i można je odznaczyć. Zewnętrzni agenci i połączone hosty nie mogą go dostać. Urządzenia sparowane wcześniej go nie mają i trzeba je sparować ponownie.

## Znane ograniczenia

- Szablony to pliki Markdown. Formularze YAML GitHuba nie są czytane.
- Opis elementu Azure DevOps jest pokazany tak, jak go zwraca serwer, także gdy to HTML.
- `read_issue` nie zwraca `linkedPullRequests`.
- Nie wykonano próby z prawdziwym kontem na żadnym hoście ani na Windows. `forge-issues.e2e.ts` biegnie na `windows-latest` w `tauri.yml`, ale jeszcze go tam nie uruchomiono.
