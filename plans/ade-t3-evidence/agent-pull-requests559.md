# Narzędzia PR i CI dla agentów oraz zgoda na hooki

Wiersze: FORGE-13, CHAT-42

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. macOS ARM64, MacLna559.app, SHA-256 `0e3b8db9559c8893fdaa52b27e020d26d6f5bf649d516d54e19ce818d3a4fc54`. Ubuntu ARM64, SHA-256 `7bbe7266e67ce1ba313726450c49266b880a705eb13583d3928357ca8401e5f1`.

## Co zmieniono

Agent miał dotąd tylko obserwację PR i odnośniki do zgłoszeń, a Codex nie dostawał tego serwera wcale. Teraz agenci ACP i Codex mają 16 kolejnych narzędzi o nazwach z T3 Code: odczyt, listę, tworzenie, edycję, odpowiedzi, recenzję i scalanie PR, `ci_logs`, `ci_rerun`, odnośniki do PR oraz przewodniki.

Przed pushem z `pull_request_create` ADE sprawdza hooki `pre-push`, `reference-transaction` i `hook.<name>.command`. Poniżej pełnego dostępu pokazuje kartę z gałęzią, plikami i poleceniami. Karta ma tylko „Allow” i „Deny”. Jeżeli hooki zmienią się w trakcie czytania, pytanie wraca, najwyżej trzy razy.

## Testy

`ade/web/e2e/agent-pull-requests.e2e.ts` wywołuje narzędzia przez ten sam program, który dostaje agent, z testowym `gh` i lokalnym repozytorium zdalnym:

- karta podaje gałąź, plik hooka i skonfigurowane polecenie, bez „Always allow”;
- po „Deny” i po zatrzymaniu tury gałąź nie trafia do repozytorium, a hook się nie uruchamia;
- po „Allow” hook działa, gałąź jest wysłana, a PR przypięty do wątku;
- pełny dostęp nie pyta;
- obcy wątek i obce repozytorium są odrzucane;
- scalanie z nieaktualnym `expectedHeadSha` nie wywołuje `gh pr merge`.

Trzeci test uruchamia zainstalowany `codex-cli` 0.179.0; atrapą jest model. Codex najpierw pyta o samo narzędzie, potem ADE o hooki, a adres PR wraca do modelu. Wymaga `ADE_REAL_CODEX=<ścieżka do codex>`.

Wynik: macOS 3/3, Ubuntu 6/6 w trzech powtórzeniach (test Codeksa pominięty). `forge-watch.e2e.ts` przeszedł na Ubuntu 12/12 na wcześniejszej kompilacji tego dnia (SHA-256 `1c208e1397e8da34e2ba929ea802b3faef3cc78dbc9f2be9d38a1e37e9c47a64`). W Rust 13 testów w `forge/agent_tests.rs` sprawdza też stronicowanie, powtarzanie zadań CI, zmianę hooków w trakcie pytania i push z innego worktree.

W jednym z wcześniejszych przebiegów testu Codeksa na macOS zamykanie przekroczyło limit CEF. Próbka stosu z wolnego zamknięcia pokazała oczekiwanie w `cef::shutdown()`, opisane w [teardown.md](teardown.md). Studio było wtedy mocno obciążone.

## Różnice względem T3 Code

- Narzędzia działają tylko w repozytorium wątku. Brak `private`, `environmentId`, metody scalania `fast-forward` i `until` w obserwacji.
- Stos PR jest wyliczany z gałęzi, bez identyfikatorów stosu dostawcy.
- Przewodniki są tylko w pamięci, a tych napisanych przez agenta strona PR nie pokazuje.
- `pull_request_create` działa na GitHubie i GitLabie.
- ADE samo pokazuje kartę, więc każdy dostawca o hooki pyta. T3 Code u dostawcy bez pytań wysyła gałąź z pominięciem hooków i informuje o tym agenta.
- Nie wykonano próby na prawdziwym GitHubie ani GitLabie, ani na Windows.
