# Recenzja i scalanie PR na każdym obsługiwanym hoście

Wspólne dla obu wierszy: Studio, macOS 27.3 ARM64, podpisany `Agent.app` (debug) 0.1.138, SHA-256 pliku `ade-tauri` `fd6edf7bedb08ed444a84a031980cc2371ef4a83c6e60105ff7fa010834c51a7`. Punkt odniesienia T3 Code 3f4e5a2: `GitHubPullRequestApi.ts`, `GitLabPullRequestCli.ts`, `BitbucketPullRequestApi.ts`, `AzureDevOpsPullRequestCli.ts`, `pullRequestReviewStore.ts`.

Co było symulowane: hosty. Zamiast `gh`, `glab`, `gt`, `az` i `curl` działał nagrany klient z repozytorium (`ade/web/e2e/fixtures/forge-gh.rs`, w testach Rust skrypty powłoki), który zapisuje każde wywołanie i to, co dostał na stdin. Katalogi domowe były jednorazowe, Git prawdziwy, w lokalnych repozytoriach. Nie użyto żadnego konta i nic nie wysłano do GitHuba, GitLaba, Bitbucketa, Azure DevOps ani Forgejo. Odpowiedzi hostów ułożono według klientów T3 Code, a nie z nagrania prawdziwego serwera.

## FORGE-07: szkice, recenzja, wątki, reakcje i pola PR

Wiersz: FORGE-07

Data: 2026-12-23

Rewizja: e0525450 (zawiera 62fbd573, 3bffee23 i 214e2abc)

Wynik: spełniony. W ostatnim przebiegu `forge-actions.e2e.ts` 15/15 bez powtórzeń. Testy jednostkowe: ade-tauri 1663/1663, web 2927 (2 pominięte), ade-core 548 zaliczonych, 6 pominiętych i 1 błąd niezwiązany z tym obszarem: `the_installed_codex_prints_the_committed_schema`, bo na Studio jest nowszy codex-cli 0.180.0.

Test: `bunx playwright test forge-actions.e2e.ts` (testy z „FORGE-07” w nazwie), `cargo test -p ade-tauri --locked` (`forge::host_tests`, `forge::tests`), `ade/web/src/forge-drafts.test.ts`

Luka przed zmianą: recenzja odrzucona przez host kasowała szkice komentarzy i tekst, choć komunikat mówił „Your draft comments are kept.”. Szkice znikały też po przejściu do innego PR.

Kroki w spakowanej aplikacji:

1. Szkic przy linii z zakładki Code i tekst recenzji, „Request changes”, a host odpowiada HTTP 502. Widać błąd, tekst i szkic zostają. Zostają też po zmianie zakładki, przejściu do innego PR i powrocie oraz po zamknięciu i ponownym uruchomieniu aplikacji. Po naprawie hosta druga próba wysyła jedno żądanie ze ścieżką, linią, stroną i commitem, a szkic znika. Zwykły komentarz odrzucony przez host też zostaje w polu.
2. Na GitHubie: odpowiedź w wątku, zamknięcie i ponowne otwarcie wątku, dodanie reakcji i cofnięcie własnej, zmiana treści własnego komentarza w rozmowie i przy linii (cudzy nie ma przycisku Edit), tytuł, baza, recenzent (dodanie i usunięcie), etykieta (dodanie i usunięcie) i opis. Dla każdego kroku sprawdzono dokładnie jedno zapisane polecenie i jego treść, także dla tekstu `--draft` i znaków `$` oraz odwrotnych apostrofów.
3. Bitbucket: recenzja z komentarzem do linii i tekstem, a host odrzuca samo zatwierdzenie. Strona mówi „2 of 3 parts of the review were posted”, wysłane części znikają ze szkicu, a ponowienie wysyła tylko zatwierdzenie.
4. Przypadek brzegowy, Azure DevOps: komentarze i wątki są widoczne, bez pola odpowiedzi, reakcji i formularza recenzji. „Edit on the host” i „Comment on the host” prowadzą do strony PR (adres przechwycony przez `ADE_MEDIA_TOOLS`, przeglądarka się nie otworzyła). Tytuł zaczynający się od `@` idzie przez stdin. Diff pochodzi z lokalnego Gita.

Testy Rust sprawdzają resztę: pozycje komentarzy GitLaba po obu stronach diffu i na kilku liniach, zatwierdzenie na końcu, odmowę, gdy linii nie ma w diffie, wątki, reakcje i edycję w GitLabie, rozmowę i recenzentów Bitbucketa, komplet zmian Forgejo oraz odmowę Rust dla komentarza, edycji i recenzji w Azure DevOps.

Poprawione po przeglądzie (214e2abc):

- W Bitbuckecie „Request changes” odrzucone już po wysłaniu komentarzy nie dało się ponowić, bo Agent żądał tekstu. Sama ocena bez tekstu teraz przechodzi (`a_bitbucket_conversation_and_review_go_through_its_comments`).
- Wyczyszczenie opisu w GitLabie działa (`a_gitlab_description_is_sent_whole_and_can_be_cleared`). Prawdziwy `glab` 1.141.0 pomija puste `--description=`, co pokazała próba przeciw lokalnemu serwerowi, opisana w [forge-issues-w1.md](forge-issues-w1.md).

Zakres hostów jest taki jak w T3 Code: zmiana bazy tylko w GitHubie i GitLabie, reakcji nie ma w Bitbuckecie i Azure DevOps, a Forgejo nie odpowiada w wątkach i ich nie zamyka.

## FORGE-08: scalanie i pozostałe akcje PR

Wiersz: FORGE-08

Data: 2026-12-23

Rewizja: e0525450 (zawiera 62fbd573, 3bffee23 i 214e2abc)

Wynik: spełniony. Ten sam przebieg co wyżej, 15/15 bez powtórzeń.

Test: `bunx playwright test forge-actions.e2e.ts` (testy z „FORGE-08” w nazwie i „a merge asks first”), `cargo test -p ade-tauri --locked` (`a_queued_pull_request_is_dequeued_and_one_that_waits_for_checks_stops_waiting`, `bitbucket_merges_and_declines_but_does_not_reopen`, `gitlab_merges_now_or_later_and_reverts_deletes_and_opens_up_a_branch`, `azure_changes_go_through_az_and_comments_are_left_to_the_host`, `forgejo_changes_name_their_endpoint_and_body`, `each_pull_request_action_runs_its_own_command`)

Luka przed zmianą: „Remove from queue” nie wyjmowało PR, który już był w kolejce GitHuba. W GitLabie akcja była widoczna, ale Rust ją odrzucał, a zwykłe scalenie `glab` czekało na pipeline. Revert, usunięcie gałęzi i „maintainer edits” GitLaba oraz scalanie w Forgejo, Bitbuckecie i Azure DevOps nie działały.

Kroki w spakowanej aplikacji, GitHub:

| Akcja | Zapisane polecenie |
|---|---|
| Squash and merge | `gh pr merge 7 --squash --match-head-commit=…` po potwierdzeniu, Escape nic nie wysyła |
| Create a merge commit | `gh pr merge 7 --merge --match-head-commit=pushed` |
| Rebase and merge | `gh pr merge 7 --rebase --match-head-commit=oid7` |
| Merge when ready | `gh pr merge 7 --squash --auto --match-head-commit=oid7` |
| Remove from queue, samo auto-merge | `gh pr merge 7 --disable-auto` |
| Remove from queue, PR w kolejce | mutacja `dequeuePullRequest` z id PR |
| Convert to draft, Ready for review | `gh pr ready 7 --undo`, `gh pr ready 7` |
| Allow, Disallow edits from maintainers | `PATCH …/pulls/7` z `maintainer_can_modify=true` i `false` |
| Approve workflows to run | po potwierdzeniu dwa oczekujące przebiegi zatwierdzone |
| Update branch | `gh pr update-branch 7` |
| Close, Reopen | `gh pr close 7` po potwierdzeniu, `gh pr reopen 7` |
| Revert PR | `gh pr revert 7` po potwierdzeniu |
| Delete branch | `DELETE …/git/refs/heads/branch-7` po potwierdzeniu |

Przypadki brzegowe:

1. Nowy push: PR jest otwarty na `oid7`, host ma już `pushed`. Scalenie zostaje odrzucone przed pytaniem i żadne `pr merge` nie wychodzi. Strona od razu pokazuje „Load new commits”. Po jego użyciu scalenie przechodzi z nowym commitem. Tak samo „Approve” bez komentarzy: przed poprawką 214e2abc zatwierdzało commity, których użytkownik nie widział. Teraz zostaje odrzucone, a po „Load new commits” wychodzi jedna recenzja.
2. Bitbucket: scalenie i odrzucenie działają, pytanie uprzedza, że odrzuconego PR nie da się otworzyć. Po odrzuceniu menu ma tylko „Copy link”, a `forge_act` z `reopen` odmawia w Rust bez wywołania hosta.
3. GitLab, scalenie fast-forward: nie tworzy commitu scalenia, więc „Revert PR” odmawiało. Teraz cofa jedyny commit PR, a przy kilku nadal odmawia i nic nie zapisuje (test Rust `gitlab_reverts_the_only_commit_of_a_fast_forward_merge_and_refuses_several`).
4. Azure DevOps: scalenie przez `az repos pr update --status completed --squash true`, menu bez Rebase i Update branch.

## Znane ograniczenia

- Aplikacja przy zamykaniu bywa przerywana przez watchdog Chromium, gdy Studio jest przeciążone ([teardown.md](teardown.md)). We wcześniejszych przebiegach, przy obciążeniu 55–65, trafiał w różne testy po ich asercjach. W przebiegu 23.12 trafił raz w „a pull request opens a linked unsent draft in another selected repository” i nie wystąpił w następnym, pełnym przebiegu tego pliku.
- Na Windows `az` to `az.cmd`. Uruchomienie takiego pliku sprawdza test `forge::run::windows_tests::az_runs_as_the_batch_file_its_installer_puts_on_the_path`, który biegnie tylko na `windows-latest` (`tauri.yml`). Jeszcze go nie uruchomiono.
- Nie wykonano próby z prawdziwym kontem na żadnym hoście.
