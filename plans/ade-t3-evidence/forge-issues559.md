# Obsługa zgłoszeń Forgejo

Wiersze: FORGE-14 (częściowo)

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. macOS ARM64, IssueFile559.app. SHA-256 programu `f763f68812b328a209f17994aefb4936a7aa1e5b2c77d55c0bca29a80d28a5ea`.

Test: `bun run e2e e2e/forge-watch.e2e.ts e2e/forge-actions.e2e.ts e2e/forge.e2e.ts`. W katalogu `/tmp/ade-622-47a0` na Studio znajdują się dzienniki `chat559/forgeFileB559/log`, `chat559/forgeTourC559/log`, `forgeFinal559.log` i `issueFileWeb559.log`.

Wynik: W pierwszym przebiegu przeszło 27 z 29 prób. W kopii testowej brakowało pliku forge-reviewer.rs. Po jego dołączeniu powtórzono obie próby przewodnika po zmianach dla Claude i Codex. Obie przeszły. Na Studio przeszło też 1220 testów Tauri i 2755 testów Vitest.

W oknie wybrano szablon z .forgejo/ISSUE_TEMPLATE i utworzono zgłoszenie z etykietą. Kontrolowany program gt odebrał dane na standardowym wejściu. Test sprawdził także tytuł, usunięcie opisu, komentarz, reakcję, etykiety, ponowne otwarcie i unieważnienie potwierdzenia zamknięcia po zmianie zgłoszenia. Nie wykonano zapisu dla obcego komentarza, nieznanej etykiety ani numeru PR. Test Rust forgejo_templates_stay_inside_the_repository sprawdził odrzucenie dowiązań do szablonów spoza repozytorium.

Osobno zbudowano gt 1.2.0 z kodu wydania 44a4491. Lokalny serwer HTTP porównał metodę, ścieżkę i JSON wysłane przez prawdziwy program dla PATCH, POST i DELETE. Wszystkie trzy próby przeszły po dodaniu do serwera testowego obsługi przesyłania fragmentami. Dziennik `gt-src559/requestsB.log`. Test nie wymagał konta użytkownika ani publikacji zgłoszenia.

## Powiązania zgłoszeń przez MCP

W pierwszej próbie `chat559/forgeLinkA559/log` ponowne ręczne przypięcie odziedziczyło oznaczenie agenta. Magazyn przywraca pominięte pola rozszerzeń z wcześniejszego zapisu. Po usunięciu ostatniego powiązania zapisywana jest więc pusta mapa. Zmiana przez MCP odświeża listę w otwartym panelu przez TanStack Query.

Na IssueEvent559.app (SHA-256 `9b252b660fa1d78b740e922770d24ee7107bc9ac28b85474dff294ec2a16e377`) przeszły oba testy w `chat559/forgeLinkB559/log` oraz 1220 testów w `forgeLinkFinal559.log`. Test ACP uruchomił proces MCP aplikacji, sprawdził wielokrotne przypięcie i odpięcie, zmianę źródła na ręczne, odświeżanie bez przeładowania oraz odmowę dla innego projektu, wątku, repozytorium i po cofnięciu zaufania.

W `chat559/forgeCombined559/log` przeszło 29 scenariuszy, ale proces zakończył się błędem podczas sprzątania profili CEF. Kopia app.ts na Studio była starsza od pliku w repozytorium i wliczała w limit pierwsze usuwanie wszystkich profili. Na Studio nie pozostały uruchomione procesy tej paczki ani katalogi testowe w katalogu przebiegu.

Na IssueRemote559.app (SHA-256 `c329062938b518cecda317265554c96878bc592f67c8d8099738cf259ecbe4dd`) po synchronizacji app.ts i obu programów testowych przeszło 29/29 w 2,1 min wraz ze sprzątaniem. Na Studio `chat559/forgeRemoteB559/log` zawiera cały przebieg, `chat559/forgeRemoteA559/log` osobną próbę ACP. Sprawdzono adresy GitHub, GitLab z podgrupą i Forgejo. Zmiana origin zachowała zapisany tytuł, zablokowała przypisanie stanu zgłoszenia o tym samym numerze z innego repozytorium i uniemożliwiła odpięcie przez MCP do przywrócenia repozytorium. Klienci hostów byli kontrolowani przez test. Podpis ad hoc przeszedł kontrolę codesign. Podczas testu CEF odnotował błąd ustalania kategorii podpisu procesu. Próba nie potwierdza podpisu dystrybucyjnego.

Otwarte pozostają m.in. próby z działającą instancją Forgejo, pełna obsługa Azure DevOps oraz kontrola zapisu ze zdalnego klienta.
