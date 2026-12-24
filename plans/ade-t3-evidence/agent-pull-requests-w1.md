# Narzędzia PR i CI dla agentów na każdym hoście

Studio, macOS 27.3 ARM64, podpisany `Agent.app` (debug) 0.1.138, SHA-256 pliku `ade-tauri` `04ca2e37867eebbf07930e63b01f87e380b28cded35d054a289eafa06b75835d`. Punkt odniesienia T3 Code 3f4e5a2: `mcp/toolkits/pullRequests/tools.ts`. Wcześniejszy zapis, z kartą zgody na hooki i Linuksem: [agent-pull-requests559.md](agent-pull-requests559.md).

Co było symulowane: hosty i agent. Zamiast `gh` i `glab` działał nagrany klient (`ade/web/e2e/fixtures/forge-gh.rs`), który zapisuje każde wywołanie. Agentem był skrypt ACP, a narzędzia wywoływał test przez ten sam program MCP (`ade-pull-requests`), który dostaje agent. Przewodnik napisał program testowy `forge-reviewer.rs`, więc żaden model nie został wywołany. Repozytoria Git były prawdziwe i lokalne, katalogi domowe jednorazowe. Nie użyto żadnego konta i nic nie wysłano poza komputer. Odpowiedzi hostów ułożono według klientów T3 Code, a nie z nagrania prawdziwego serwera.

## FORGE-13: 18 narzędzi MCP

Wiersz: FORGE-13

Data: 2026-12-24

Rewizja: 0e5d347d w CI na macOS i Ubuntu 24.04, 1bd2e805 w CI na Windows Server 2025, 94a2f350 (zawiera 60c6aeb2, 214e2abc i 78553f22) na Studio

Wynik: spełniony na macOS, Linuksie i Windows (przebiegi CI niżej). Na Studio `agent-pull-requests.e2e.ts`: 7 zaliczonych, 1 pominięty (wymaga zainstalowanego Codeksa, `ADE_REAL_CODEX`). Testy jednostkowe ade-tauri 1667/1667.

Test: `bunx playwright test agent-pull-requests.e2e.ts` (testy z „FORGE-13” w nazwie), `cargo test -p ade-tauri --locked` (`forge::agent::agent_tests`, `forge::tests`)

Luka przed zmianą: `ci_logs` i `ci_rerun` działały tylko na GitHubie, filtr `involvement` tylko na GitHubie, a `pull_request_create` tylko na GitHubie i GitLabie. Adres PR z Bitbucketa i Azure DevOps nie był rozpoznawany. `list_thread_pull_requests` nie miało kursora. Test aplikacji nie wywoływał wszystkich narzędzi.

Kroki w spakowanej aplikacji, GitHub. `tools/list` podaje wszystkie 18 nazw, a każde narzędzie zostało wywołane:

| Narzędzie | Co sprawdzono |
|---|---|
| `link_pull_request`, `link_pull_requests` | link z adresem PR, adres obcego repozytorium wraca w `invalidUrls` |
| `list_thread_pull_requests` | stan PR i `nextCursor` |
| `watch_pull_request`, `unwatch_pull_request` | obserwacja włączona, potem wyłączona z `wasWatching` |
| `unlink_pull_requests`, `unlink_pull_request` | filtr `merged` niczego nie odpina, numer odpina |
| `write_pull_request_guides`, `read_pull_request_guide` | przewodnik powstaje w tle, jest nieprzestarzały i wskazuje plik oraz linię |
| `pull_request_list` | `involvement: reviewing` wysyła `review-requested:@me` |
| `pull_request_read` | `headSha`, wynik testów CI, liczba otwartych wątków, diff |
| `pull_request_create` | brakujące commity są wypchnięte, a otwarty już PR gałęzi wraca z `created: false` |
| `pull_request_update` | `gh pr edit 9 --title=New`, `--add-label=api`, `gh pr close 9` |
| `pull_request_respond` | komentarz, a w wątku odpowiedź i zamknięcie |
| `pull_request_review` | jedno żądanie z `APPROVE` i commitem, który agent przeczytał |
| `ci_logs` | dwie ostatnie linie nieudanego zadania, `truncated: true` |
| `ci_rerun` | `gh run rerun 5 --failed` |
| `pull_request_merge` | niżej |

Przypadek brzegowy: po odczycie ktoś wypycha nowy commit. `pull_request_merge` z poprzednim `expectedHeadSha` odmawia („moved from … to pushed. Nothing was merged.”) i żadne `gh pr merge` nie wychodzi. Po podaniu nowego commitu scalenie idzie raz, z `--match-head-commit=pushed`.

GitLab w tej samej aplikacji: log zadania z API, ponowne uruchomienie przez `POST …/jobs/1/retry`, odmowa scalenia po przesunięciu gałęzi i scalenie z `--sha=second`.

Bitbucket w tej samej aplikacji. Ten host podaje commity skrócone do 12 znaków, a przed poprawką 78553f22 aplikacja wymagała 40. Przewodnik i „Work on PR” odmawiały, a agent, który podał pełny commit z Gita, dostawał odmowę recenzji i scalenia, bo „commit się przesunął”. Test sprawdza na prawdziwym lokalnym repozytorium, że:

1. `write_pull_request_guides` zapisuje przewodnik dla skróconego commitu,
2. zatwierdzenie i scalenie z pełnym commitem dochodzą do hosta,
3. „Work on PR” otwiera kopię na pełnym commicie PR.

Commit, którego nie ma lokalnie, jest pobierany razem z gałęzią PR, bez przesuwania żadnej lokalnej referencji (`a_commit_the_host_shortened_is_found_here_or_comes_with_its_branch`). Skrót krótszy niż 7 znaków nie uchodzi za ten sam commit (`a_shortened_commit_is_the_same_commit_and_a_few_letters_are_not`).

Testy Rust sprawdzają pozostałe hosty na nagranych klientach: logi i ponowne uruchomienie w Bitbucket Pipelines, tworzenie PR w Forgejo, Bitbuckecie i Azure DevOps, filtr „moje” i „do recenzji” na każdym hoście, strony listy linków po 50 oraz odmowę `ci_logs` i `ci_rerun` w Azure DevOps i Forgejo, jak w T3 Code.

Poprawione po przeglądzie (214e2abc), sprawdzone testami Rust na nagranym `glab`:

- Recenzja wysłana tylko w części mówiła agentowi „The rest is kept here; send it again.”, choć agent nie ma szkicu, więc wysłałby wszystko drugi raz. Teraz podaje kolejność części i każe wysłać tylko brakujące (`a_review_that_stops_halfway_tells_the_agent_not_to_post_it_all_again`).
- Listy GitLaba kończyły się po cichu na 100 pozycjach. Teraz są czytane stronami, do 500 (`a_long_gitlab_list_is_read_in_pages_of_a_hundred`).

## Przebiegi CI

Na macOS i Ubuntu (51427270660) oraz na Windows (51465713445) przeszły w spakowanej aplikacji:

- „FORGE-13: each of the 18 tools does its work through the bridge and names the host's command”,
- „FORGE-13: on GitLab a failed job's log is read, the job starts again, and a moved head stops the merge”,
- „FORGE-13: Bitbucket shortens a commit, and a guide, an approval, a merge and Work on PR still reach the whole one”,
- „CHAT-42 FORGE-13: an agent's push waits on a card that names the hooks, and pushes only after Allow”.

„FORGE-13: an installed Codex opens a pull request through Agent's server” był pominięty na każdym systemie, bo CI nie ma Codeksa. Wiersz nie wymaga konkretnego agenta. Testy Rust `forge::agent::agent_tests` (23) przeszły na macOS i Ubuntu. Na Windows się nie kompilują, bo używają skryptów powłoki.

## Różnice względem T3 Code

- Narzędzia działają w repozytorium wątku. Nie ma `environmentId`, prywatnych PR, identyfikatora stosu w `pull_request_create`, `until` w obserwacji ani scalania `fast-forward`.
- Przewodniki są tylko w pamięci aplikacji.
- PR z forka w Bitbuckecie: gałęzi forka nie ma w `origin`, więc skrócony commit, którego brak lokalnie, nie zostanie pobrany i aplikacja odmówi z powodem. T3 Code ma to samo ograniczenie.
- Nie wykonano próby z prawdziwym kontem.
