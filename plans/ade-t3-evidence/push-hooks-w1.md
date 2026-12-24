# Hooki Git przed pushem narzędzia PR

## CHAT-42

Wiersz: CHAT-42

Data: 2026-12-23, przebiegi CI dopisane 2026-12-24

Rewizja: 5fa61f17 (gałąź ade-w1-agents, baza d5e2b573), czyste drzewo. ADE 0.1.138, paczka debug Agent.app podpisana skryptem `ade/scripts/sign-tauri.sh`, SHA-256 programu `Contents/MacOS/ade-tauri` `2b1598e8f09167d9d201f250dd2cf8534133a2fb82bd128e80dc7558c87b4cb6`. CLI 0.1.159, SHA-256 `570a1b618dc884d7062e920a20f440865acf37297af4e9f6ca1fe4fed6e71a7e`. Mac Studio, macOS 27.3 ARM64. Odniesienie T3 Code 3f4e5a2.

Test: `ade/web/e2e/agent-pull-requests.e2e.ts` 5/5 testów CHAT-42 w spakowanej aplikacji. Rust: `forge::agent` w `ade-tauri`, w tym `below_full_access_a_push_with_hooks_waits_for_a_yes` i `where_nobody_can_be_asked_the_push_runs_no_hook_and_says_so`.

Wynik: Na macOS zaliczone wszystkie testy CHAT-42. Test z zainstalowanym Codeksem (FORGE-13) pominięty, bo wymaga `ADE_REAL_CODEX`. W CI pięć testów CHAT-42 przeszło na macOS, Linuksie i Windows.

Kroki i to, co pokazał przebieg. Repozytorium miało plik `pre-push` i hook `audit` z konfiguracji Git:

1. W trybie domyślnym `pull_request_create` otworzyło kartę z gałęzią `topic`, plikiem `.git/hooks/pre-push` i poleceniem hooka `audit`. Karta nie miała żadnego przycisku „always”. Po „Deny” gałęzi nie było na serwerze, hook nie ruszył, PR nie powstał, a agent dostał odmowę. „Stop” też niczego nie wypchnął i nie został zgłoszony jako odmowa. Po „Allow” hook ruszył i PR powstał.
2. W trybie Plan ta sama karta zatrzymała push do czasu „Allow”.
3. W Full access hooki ruszyły bez karty.
4. Gdy agent wywołał narzędzie po zakończeniu tury, karty nie było gdzie pokazać. Push poszedł z wyłączonymi hookami, PR powstał, a w wyniku narzędzia agent dostał zdanie, że hooków nie uruchomiono. Wcześniej takie wywołanie kończyło się błędem.
5. Sesja `agent serve` dostała te same narzędzia i czekała na tej samej karcie. Wcześniej nie miała ich wcale.

Testy Rust na prawdziwym Git pokazują też, że wyłączenie dotyczy jednego pusha i nie zmienia konfiguracji, oraz że hook, którego nazwy nie da się podać w `git -c` (ma znak `=`), wstrzymuje push zamiast ruszyć bez pytania. Przegląd znalazł hook, którego własna nazwa kończy się na `.command`: ruszał mimo wyłączenia, a karta skracała jego nazwę. Testy obejmują teraz oba przypadki.

Różnica względem T3 Code: tam bez hooków pushują dostawcy, którzy nie umieją pokazać monitu. W ADE o hooki pyta samo okno, więc umie to każdy dostawca z tymi narzędziami. Bez hooków idzie tylko wywołanie poza turą.

Symulowane: `gh`, serwer ACP i model to skrypty, a zdalne repozytorium to katalog na dysku. Git i hooki były prawdziwe.

Przebiegi CI. macOS i Linux: `tauri.yml` 51427270660, main `0e5d347d`, paczka release. Windows: 51465713445, gałąź `ade-win-all`, głowa `716dc8eb` z kodem `1bd2e805`. Rust `ade-tauri` na trzech systemach także w 51427270660.

- „CHAT-42 FORGE-13: an agent's push waits on a card that names the hooks, and pushes only after Allow”, „CHAT-42: full access runs the hooks without a card”, „CHAT-42: Plan asks before the hooks too, and pushes nothing until Allow”, „CHAT-42: with no turn to ask in, the push runs no hook and the agent is told” i „CHAT-42: an Agent session has the tools, and its push waits on the same card”: przeszły na macOS, Linuksie i Windows.
- „CHAT-42: declining a pull request push runs no local hooks and keeps the branch local” z `review-actions.e2e.ts`, czyli push z okna, a nie od agenta: przeszedł na macOS i Linuksie, na Windows pominięty.
- `forge::agent::agent_tests`: przeszły na macOS i Linuksie. Na Windows się nie kompilują.

Hook `reference-transaction` sprawdzał dotąd tylko test pusha z okna. Drogę narzędzia agenta sprawdza od 2026-12-24 `a_reference_transaction_hook_is_named_too_and_runs_only_after_a_yes`: karta wymienia oba pliki, odmowa niczego nie uruchamia, bez karty push idzie bez hooka, a po zgodzie hook rusza. Przeszedł na Studio, macOS ARM64, razem z całym modułem: 24 z 24 na drzewie `5c428a19` z tym testem. Na Linuksie uruchomi go zwykły przebieg `tauri.yml`.

Nie sprawdzono: hooka `reference-transaction` na Windows.

Kontrole na rewizji z nagłówka: CLI 1157, 135, 3, 1 i 7 testów bez błędów (4 pominięte), `ade-tauri` 1632 bez błędów, `ade-core` 550 bez błędów, 6 pominiętych i 1 nieudany: `the_installed_codex_prints_the_committed_schema`, bo na Studio zainstalowano nowszego Codeksa 0.180.0 niż zapisany schemat. Tego schematu ta gałąź nie zmienia, a w CI bez Codeksa test niczego nie porównuje. Clippy z ostrzeżeniami jako błędami i `cargo fmt --check` bez uwag w obu projektach. Web: 2921 testów Vitest (2 pominięte), TypeScript, oxlint i oxfmt bez błędów.
