# Recenzja i scalanie PR na każdym obsługiwanym hoście

Wspólne dla obu wierszy: Studio, macOS 27.3 ARM64, podpisany `Agent.app` (debug) 0.1.138, SHA-256 pliku `ade-tauri` `04ca2e37867eebbf07930e63b01f87e380b28cded35d054a289eafa06b75835d`. Punkt odniesienia T3 Code 3f4e5a2: `GitHubPullRequestApi.ts`, `GitLabPullRequestCli.ts`, `BitbucketPullRequestApi.ts`, `AzureDevOpsPullRequestCli.ts`, `pullRequestReviewStore.ts`.

Co było symulowane: hosty. Zamiast `gh`, `glab`, `gt`, `az` i `curl` działał nagrany klient z repozytorium (`ade/web/e2e/fixtures/forge-gh.rs`, w testach Rust skrypty powłoki), który zapisuje każde wywołanie i to, co dostał na stdin. Katalogi domowe były jednorazowe, Git prawdziwy, w lokalnych repozytoriach. Nie użyto żadnego konta i nic nie wysłano do GitHuba, GitLaba, Bitbucketa, Azure DevOps ani Forgejo. Odpowiedzi hostów ułożono według klientów T3 Code, a nie z nagrania prawdziwego serwera.

## FORGE-07: szkice, recenzja, wątki, reakcje i pola PR

Wiersz: FORGE-07

Data: 2026-12-24

Rewizja: 94a2f350 (zawiera 62fbd573, 3bffee23, 214e2abc i 78553f22) na Studio, 0e5d347d w CI na macOS i Ubuntu 24.04, 1bd2e805 w CI na Windows Server 2025

Wynik: spełniony na macOS, Linuksie i Windows (przebiegi CI niżej). Na Studio `forge-actions.e2e.ts` 15/15 i `forge-private-drafts.e2e.ts` 1/1, bez powtórzeń. Testy jednostkowe: ade-tauri 1667/1667, web 2927 (2 pominięte), ade-core 548 zaliczonych, 6 pominiętych i 1 błąd niezwiązany z tym obszarem: `the_installed_codex_prints_the_committed_schema`, bo na Studio jest nowszy codex-cli 0.180.0.

Test: `bunx playwright test forge-actions.e2e.ts forge-private-drafts.e2e.ts` (testy z „FORGE-07” w nazwie), `cargo test -p ade-tauri --locked` (`forge::host_tests`, `forge::tests`), `ade/web/src/forge-drafts.test.ts`

Luka przed zmianą: recenzja odrzucona przez host kasowała szkice komentarzy i tekst, choć komunikat mówił „Your draft comments are kept.”. Szkice znikały też po przejściu do innego PR.

Kroki w spakowanej aplikacji:

1. Szkic przy linii z zakładki Code i tekst recenzji, „Request changes”, a host odpowiada HTTP 502. Widać błąd, tekst i szkic zostają. Zostają też po zmianie zakładki, przejściu do innego PR i powrocie oraz po zamknięciu i ponownym uruchomieniu aplikacji. Po naprawie hosta druga próba wysyła jedno żądanie ze ścieżką, linią, stroną i commitem, a szkic znika. Zwykły komentarz odrzucony przez host też zostaje w polu.
2. Na GitHubie: odpowiedź w wątku, zamknięcie i ponowne otwarcie wątku, dodanie reakcji i cofnięcie własnej, zmiana treści własnego komentarza w rozmowie i przy linii (cudzy nie ma przycisku Edit), tytuł, baza, recenzent (dodanie i usunięcie), etykieta (dodanie i usunięcie) i opis. Dla każdego kroku sprawdzono dokładnie jedno zapisane polecenie i jego treść, także dla tekstu `--draft` i znaków `$` oraz odwrotnych apostrofów.
3. Bitbucket: recenzja z komentarzem do linii i tekstem, a host odrzuca samo zatwierdzenie. Strona mówi „2 of 3 parts of the review were posted”, wysłane części znikają ze szkicu, a ponowienie wysyła tylko zatwierdzenie.
4. Przypadek brzegowy, Azure DevOps: komentarze i wątki są widoczne, bez pola odpowiedzi, reakcji i formularza recenzji. „Edit on the host” i „Comment on the host” prowadzą do strony PR (adres przechwycony przez `ADE_MEDIA_TOOLS`, przeglądarka się nie otworzyła). Tytuł zaczynający się od `@` idzie przez stdin. Diff pochodzi z lokalnego Gita.
5. Sesja prywatna i zwykła na tym samym PR: każda ma własny szkic. Tekst z prywatnej nie pojawia się w zwykłej ani w `localStorage`, także po ponownym uruchomieniu aplikacji, a zwykły szkic wraca po nim z dysku. Sesja prywatna to prawdziwy `agent serve --no-session`. Przed poprawką 94a2f350 obie dzieliły jeden szkic, więc prywatny tekst mógł trafić na dysk, a zwykły szkic zginąć.

Testy Rust sprawdzają resztę: pozycje komentarzy GitLaba po obu stronach diffu i na kilku liniach, zatwierdzenie na końcu, odmowę, gdy linii nie ma w diffie, wątki, reakcje i edycję w GitLabie, rozmowę i recenzentów Bitbucketa, komplet zmian Forgejo oraz odmowę Rust dla komentarza, edycji i recenzji w Azure DevOps.

Poprawione po przeglądzie (214e2abc):

- W Bitbuckecie „Request changes” odrzucone już po wysłaniu komentarzy nie dało się ponowić, bo Agent żądał tekstu. Sama ocena bez tekstu teraz przechodzi (`a_bitbucket_conversation_and_review_go_through_its_comments`).
- Wyczyszczenie opisu w GitLabie działa (`a_gitlab_description_is_sent_whole_and_can_be_cleared`). Prawdziwy `glab` 1.141.0 pomija puste `--description=`, co pokazała próba przeciw lokalnemu serwerowi, opisana w [forge-issues-w1.md](forge-issues-w1.md).

Przebiegi CI, spakowana aplikacja:

| Test | macOS, 51427270660 | Ubuntu, 51427270660 | Windows, 51465713445 |
|---|---|---|---|
| „FORGE-07: a review the host refuses keeps its line comments and text through tabs and a restart, and goes once” | przeszedł | przeszedł | przeszedł |
| „FORGE-07: replies, threads, reactions, a comment's text and every field of the pull request are changed from its page” | przeszedł | przeszedł | przeszedł |
| „FORGE-07: Azure DevOps shows the conversation, edits the fields and leads to the host to write a comment” | przeszedł | przeszedł | przeszedł |
| „FORGE-07: a private session's review draft stays its own and off the disk” | błąd testu, niżej | przeszedł | przeszedł |

Ostatni test nie przeszedł w tym przebiegu na macOS, na Studio przeszedł. Po „New session” odczytał identyfikator sesji, zanim okno ją utworzyło, więc po restarcie szukał `[data-session="null"]`. Wcześniejsze asercje, z rozdzieleniem obu szkiców i brakiem prywatnego tekstu w `localStorage`, przeszły. Test czeka teraz na identyfikator. Kod aplikacji się nie zmienił, a poprawiony test nie był jeszcze uruchomiony na macOS.

`forge::host_tests` i `forge::tests` przeszły w tym samym przebiegu na macOS i Ubuntu. Na Windows się nie kompilują, bo nagrany klient to tam skrypt powłoki. Te same polecenia sprawdzają tam testy okna.

Zakres hostów jest taki jak w T3 Code: zmiana bazy tylko w GitHubie i GitLabie, reakcji nie ma w Bitbuckecie i Azure DevOps, a Forgejo nie odpowiada w wątkach i ich nie zamyka.

## FORGE-08: scalanie i pozostałe akcje PR

Wiersz: FORGE-08

Data: 2026-12-24

Rewizja: 94a2f350 (zawiera 62fbd573, 3bffee23, 214e2abc i 78553f22) na Studio, 0e5d347d w CI na macOS i Ubuntu 24.04, 1bd2e805 w CI na Windows Server 2025

Wynik: spełniony na macOS, Linuksie i Windows (przebiegi CI niżej). Na Studio ten sam przebieg co wyżej, 15/15 bez powtórzeń.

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

Przebiegi CI, spakowana aplikacja. Na macOS i Ubuntu (51427270660) oraz na Windows (51465713445) przeszły:

- „a merge asks first: Escape sends nothing, Confirm merges with the method picked”,
- „FORGE-08: a merge or an approval after a push is refused until the new commits are loaded”,
- „FORGE-08: every other action of the menus sends its own command, and asks first where it cannot be taken back”,
- „FORGE-08: Bitbucket merges and declines, and offers no Reopen for a declined pull request”.

Sześć testów Rust z linii „Test:” i `gitlab_reverts_the_only_commit_of_a_fast_forward_merge_and_refuses_several` przeszły na macOS i Ubuntu.

## Znane ograniczenia

- Aplikacja przy zamykaniu bywa przerywana przez watchdog Chromium, gdy Studio jest przeciążone ([teardown.md](teardown.md)). We wcześniejszych przebiegach, przy obciążeniu 55–65, trafiał w różne testy po ich asercjach. W przebiegu 23.12 trafił raz w „a pull request opens a linked unsent draft in another selected repository” i nie wystąpił w następnym, pełnym przebiegu tego pliku.
- Na Windows `az` to `az.cmd`. Uruchomienie takiego pliku sprawdza test `forge::run::windows_tests::az_runs_as_the_batch_file_its_installer_puts_on_the_path`, a uruchomienie Pythona z instalacji Microsoftu `microsofts_az_runs_its_own_python_in_utf8`. Oba przeszły na `windows-latest` w przebiegu 51427270660.
- Nie wykonano próby z prawdziwym kontem na żadnym hoście.
