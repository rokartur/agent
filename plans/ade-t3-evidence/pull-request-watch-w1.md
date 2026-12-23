# Obserwacja PR: każde wybudzenie i każde zakończenie

Uzupełnia [forgejo559.md](forgejo559.md) o Stop na sesji i próby w działającej aplikacji.

## FORGE-12: watch_pull_request

Wiersz: FORGE-12

Data: 2026-12-23

Rewizja: 94a2f350 (Stop: 09713dec). Studio, macOS 27.3 ARM64, podpisany `Agent.app` (debug) 0.1.138, SHA-256 pliku `ade-tauri` `04ca2e37867eebbf07930e63b01f87e380b28cded35d054a289eafa06b75835d`. Punkt odniesienia T3 Code 3f4e5a2, `Orchestrator.ts` i `RestartBackgroundNote.ts`.

Wynik: spełniony na macOS, Windows czeka na CI. `forge-watch.e2e.ts`, `agent-pull-requests.e2e.ts` i `forge.e2e.ts`: wszystkie zaliczone bez powtórzeń, 1 pominięty (próba z prawdziwym Codexem, bez związku z obserwacją). Testy jednostkowe ade-tauri 1667/1667.

Test: `bunx playwright test forge-watch.e2e.ts agent-pull-requests.e2e.ts forge.e2e.ts`, `cargo test -p ade-tauri --locked forge::watch`

Co było symulowane: `gh` i `gt` to nagrany klient z repozytorium, agent to `--fake-agent` albo skrypt ACP. Każda przerwa obserwacji trwała 300 ms (`ADE_FORGE_WATCH_POLL_MS`), więc prawdziwych 2 min i 30 s nie czekano. Te wartości i wybór krótszej dla Forgejo sprawdzają testy Rust. Nie użyto żadnego konta.

Luka przed zmianą: Stop na sesji nie kończył jej obserwacji, więc późniejszy błąd CI mógł wybudzić agenta, którego użytkownik właśnie zatrzymał.

| Wybudzenie | Dowód w aplikacji |
|---|---|
| Błąd CI, raz na zmianę | „a failing check wakes the session that asked once” i Forgejo |
| Wymagane sprawdzenia przeszły | „optional checks do not delay required success” |
| Komentarz innej osoby, bez jego treści; własny nie budzi | „a conflict and someone else's comment wake the session” |
| Nowa recenzja | „AUTO-13: only the last of two sessions…” |
| Konflikt z bazą | „a conflict and someone else's comment wake the session” |
| Wyjście z kolejki bez scalenia | „queue removal requires a matching head” |
| Scalenie | „Forgejo watches the selected host… stops on merge” |
| Zamknięcie bez scalenia | „…settling it ends the watch, and so does a close” |

| Zakończenie | Dowód w aplikacji |
|---|---|
| Scalenie, zamknięcie | jak wyżej, zapis znika z `forge-watches.json` |
| Stop na sesji | „Stop ends the session's watches, refuses a late one, and the next prompt says so”: zapis znika, spóźnione `watch_pull_request` zatrzymanej tury jest odrzucone, zmiana na hoście nikogo nie budzi, a następna wiadomość wymienia zakończone obserwacje. Użytkownik nadal może włączyć obserwację ze strony. Tura przerwana tylko po to, by wysłać następną wiadomość, obserwacji nie kończy |
| „Stop watching” | „…and Stop ends the watch for good” |
| Odłożenie (settle) | „…settling it ends the watch”, późniejszy błąd CI nie budzi |
| Archiwum | „archiving the session stops its watch”, także po restarcie |
| Dziesiąte z rzędu wybudzenie komentarzem | „the tenth wake in a row for comments alone”: dziewiąte jeszcze nie kończy, dziesiąte mówi dlaczego, jedenasty komentarz nie budzi |
| Ósmy z rzędu błąd odczytu | „the eighth failed read in a row”: sesja dostaje powód, odczyty ustają |

Przy okazji naprawiono obserwację w Forgejo: PR z co najmniej 50 komentarzami kończył ją błędem odczytu, a pominięte sprawdzenie blokowało wiadomość o powodzeniu.

Obserwacja działa dla GitHuba, GitLaba i Forgejo. Dla Bitbucketa i Azure DevOps odmawia z powodem; wiersz ich nie wymaga. Nie wykonano próby z działającą usługą.
