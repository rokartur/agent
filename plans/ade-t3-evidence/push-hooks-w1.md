# Hooki Git przed pushem narzędzia PR

## CHAT-42

Wiersz: CHAT-42

Data: 2026-12-23

Rewizja: 5fa61f17 (gałąź ade-w1-agents, baza d5e2b573), czyste drzewo. ADE 0.1.138, paczka debug Agent.app podpisana skryptem `ade/scripts/sign-tauri.sh`, SHA-256 programu `Contents/MacOS/ade-tauri` `2b1598e8f09167d9d201f250dd2cf8534133a2fb82bd128e80dc7558c87b4cb6`. CLI 0.1.159, SHA-256 `570a1b618dc884d7062e920a20f440865acf37297af4e9f6ca1fe4fed6e71a7e`. Mac Studio, macOS 27.3 ARM64. Odniesienie T3 Code 3f4e5a2.

Test: `ade/web/e2e/agent-pull-requests.e2e.ts` 5/5 testów CHAT-42 w spakowanej aplikacji. Rust: `forge::agent` w `ade-tauri`, w tym `below_full_access_a_push_with_hooks_waits_for_a_yes` i `where_nobody_can_be_asked_the_push_runs_no_hook_and_says_so`.

Wynik: Na macOS zaliczone wszystkie testy CHAT-42. Test z zainstalowanym Codeksem (FORGE-13) pominięty, bo wymaga `ADE_REAL_CODEX`. Zostaje przebieg na Windows w CI.

Kroki i to, co pokazał przebieg. Repozytorium miało plik `pre-push` i hook `audit` z konfiguracji Git:

1. W trybie domyślnym `pull_request_create` otworzyło kartę z gałęzią `topic`, plikiem `.git/hooks/pre-push` i poleceniem hooka `audit`. Karta nie miała żadnego przycisku „always”. Po „Deny” gałęzi nie było na serwerze, hook nie ruszył, PR nie powstał, a agent dostał odmowę. „Stop” też niczego nie wypchnął i nie został zgłoszony jako odmowa. Po „Allow” hook ruszył i PR powstał.
2. W trybie Plan ta sama karta zatrzymała push do czasu „Allow”.
3. W Full access hooki ruszyły bez karty.
4. Gdy agent wywołał narzędzie po zakończeniu tury, karty nie było gdzie pokazać. Push poszedł z wyłączonymi hookami, PR powstał, a w wyniku narzędzia agent dostał zdanie, że hooków nie uruchomiono. Wcześniej takie wywołanie kończyło się błędem.
5. Sesja `agent serve` dostała te same narzędzia i czekała na tej samej karcie. Wcześniej nie miała ich wcale.

Testy Rust na prawdziwym Git pokazują też, że wyłączenie dotyczy jednego pusha i nie zmienia konfiguracji, oraz że hook, którego nazwy nie da się podać w `git -c` (ma znak `=`), wstrzymuje push zamiast ruszyć bez pytania. Przegląd znalazł hook, którego własna nazwa kończy się na `.command`: ruszał mimo wyłączenia, a karta skracała jego nazwę. Testy obejmują teraz oba przypadki.

Różnica względem T3 Code: tam bez hooków pushują dostawcy, którzy nie umieją pokazać monitu. W ADE o hooki pyta samo okno, więc umie to każdy dostawca z tymi narzędziami. Bez hooków idzie tylko wywołanie poza turą.

Symulowane: `gh`, serwer ACP i model to skrypty, a zdalne repozytorium to katalog na dysku. Git i hooki były prawdziwe. Linuksa w tym przebiegu nie sprawdzono, zostaje macierz e2e w `tauri.yml`. Plik nie pomija już Windows, ale tam nie był uruchomiony.

Kontrole na tej samej rewizji: CLI 1157, 135, 3, 1 i 7 testów bez błędów (4 pominięte), `ade-tauri` 1632 bez błędów, `ade-core` 550 bez błędów, 6 pominiętych i 1 nieudany: `the_installed_codex_prints_the_committed_schema`, bo na Studio zainstalowano nowszego Codeksa 0.180.0 niż zapisany schemat. Tego schematu ta gałąź nie zmienia, a w CI bez Codeksa test niczego nie porównuje. Clippy z ostrzeżeniami jako błędami i `cargo fmt --check` bez uwag w obu projektach. Web: 2921 testów Vitest (2 pominięte), TypeScript, oxlint i oxfmt bez błędów.
