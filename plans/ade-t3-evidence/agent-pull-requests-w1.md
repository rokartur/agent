# Narzędzia PR i CI dla agentów na każdym hoście

Studio, macOS 27.3 ARM64, podpisany `Agent.app` (debug) 0.1.138, SHA-256 pliku `ade-tauri` `fd6edf7bedb08ed444a84a031980cc2371ef4a83c6e60105ff7fa010834c51a7`. Punkt odniesienia T3 Code 3f4e5a2: `mcp/toolkits/pullRequests/tools.ts`. Wcześniejszy zapis, z kartą zgody na hooki i Linuksem: [agent-pull-requests559.md](agent-pull-requests559.md).

Co było symulowane: hosty i agent. Zamiast `gh` i `glab` działał nagrany klient (`ade/web/e2e/fixtures/forge-gh.rs`), który zapisuje każde wywołanie. Agentem był skrypt ACP, a narzędzia wywoływał test przez ten sam program MCP (`ade-pull-requests`), który dostaje agent. Przewodnik napisał program testowy `forge-reviewer.rs`, więc żaden model nie został wywołany. Repozytoria Git były prawdziwe i lokalne, katalogi domowe jednorazowe. Nie użyto żadnego konta i nic nie wysłano poza komputer. Odpowiedzi hostów ułożono według klientów T3 Code, a nie z nagrania prawdziwego serwera.

## FORGE-13: 18 narzędzi MCP

Wiersz: FORGE-13

Data: 2026-12-23

Rewizja: e0525450 (zawiera 60c6aeb2 i 214e2abc)

Wynik: spełniony. `agent-pull-requests.e2e.ts` 6/6, jeden test pominięty (wymaga zainstalowanego Codeksa, `ADE_REAL_CODEX`). Testy jednostkowe ade-tauri 1663/1663.

Test: `bunx playwright test agent-pull-requests.e2e.ts` (testy z „FORGE-13” w nazwie), `cargo test -p ade-tauri --locked` (`forge::agent::agent_tests`)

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

Testy Rust sprawdzają pozostałe hosty na nagranych klientach: logi i ponowne uruchomienie w Bitbucket Pipelines, tworzenie PR w Forgejo, Bitbuckecie i Azure DevOps, filtr „moje” i „do recenzji” na każdym hoście, strony listy linków po 50 oraz odmowę `ci_logs` i `ci_rerun` w Azure DevOps i Forgejo, jak w T3 Code.

Poprawione po przeglądzie (214e2abc), sprawdzone testami Rust na nagranym `glab`:

- Recenzja wysłana tylko w części mówiła agentowi „The rest is kept here; send it again.”, choć agent nie ma szkicu, więc wysłałby wszystko drugi raz. Teraz podaje kolejność części i każe wysłać tylko brakujące (`a_review_that_stops_halfway_tells_the_agent_not_to_post_it_all_again`).
- Listy GitLaba kończyły się po cichu na 100 pozycjach. Teraz są czytane stronami, do 500 (`a_long_gitlab_list_is_read_in_pages_of_a_hundred`).

## Różnice względem T3 Code

- Narzędzia działają w repozytorium wątku. Nie ma `environmentId`, prywatnych PR, identyfikatora stosu w `pull_request_create`, `until` w obserwacji ani scalania `fast-forward`.
- Przewodniki są tylko w pamięci aplikacji.
- Nie wykonano próby z prawdziwym kontem ani na Windows. Test aplikacji jest tam pominięty, bo hooki i agent testowy używają powłoki POSIX.
