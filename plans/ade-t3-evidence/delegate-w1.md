# Delegowanie zadania na inny model, worktree i komputer

## AUTO-01

Wiersz: AUTO-01

Data: 2026-12-23

Rewizja: 5fa61f17 (gałąź ade-w1-agents, baza d5e2b573), czyste drzewo. ADE 0.1.138, paczka debug Agent.app podpisana skryptem `ade/scripts/sign-tauri.sh`, SHA-256 programu `Contents/MacOS/ade-tauri` `2b1598e8f09167d9d201f250dd2cf8534133a2fb82bd128e80dc7558c87b4cb6`. CLI 0.1.159, SHA-256 `570a1b618dc884d7062e920a20f440865acf37297af4e9f6ca1fe4fed6e71a7e`. Mac Studio, macOS 27.3 ARM64. Odniesienie T3 Code 3f4e5a2.

Test: `ade/web/e2e/serve-tasks.e2e.ts` (trzy testy AUTO-01), `ade/web/e2e/delegate-machine.e2e.ts` (test AUTO-01) i `ade/web/e2e/child-sessions.e2e.ts` (test AUTO-01) w spakowanej aplikacji z prawdziwym CLI. CLI: `cli/tests/serve/handoff.rs`, testy `a_session_started_on_another_computer_is_listed_opened_and_stopped_from_tasks` i `a_started_session_is_no_moved_thread_and_takes_its_starters_mode_along_when_it_moves`.

Wynik: Na macOS zaliczone wszystkie wymienione testy. Zostaje przebieg na Windows w CI.

„Inny dostawca” oznacza tu innego dostawcę modelu, wskazanego identyfikatorem modelu.

Kroki i to, co pokazał przebieg:

1. Model rodzica (`fixture/first`) wywołał `delegate_task` z modelem `orchard/third` i worktree `bartlett`. Żądania dziecka trafiły na adres dostawcy `orchard`, a rodzica do jego własnego. Dziecko pracowało w `.agents/worktrees/bartlett`. Nie miało narzędzi `delegate_task` ani `StartSession`.
2. Dziecko otwarte z `/tasks` stanęło w grupie rodzica i miało własne pole wiadomości. Wiadomość wpisana w dziecku nie trafiła do historii rodzica.
3. Z `on` to samo zadanie ruszyło na drugim komputerze, na wskazanym modelu i w swoim worktree. Odpowiedź wróciła do rodzica jako wiadomość. `/tasks` rodzica pokazało dziecko jako `<komputer>:<id>`, pozwoliło je otworzyć, a po potwierdzeniu zatrzymać. Dziecko stanęło w grupie rodzica.
4. Uprawnienia: model nie mógł podać trybu w parametrach. Rodzic w `ask` dał dziecku `ask`, na tym komputerze i na drugim. Polecenie `touch` w dziecku czekało na zgodę: po „Reject” pliku nie było, po „Allow once” powstał. Serwer sesji odrzucił podniesienie trybu do `auto`. Dziecko ACP z panelu Subagents zatrzymało turę, gdy rodzic zawęził tryb.

Przebieg wykrył trzy błędy, poprawione na tej gałęzi:

- okno przerywało każdą turę wysłaną z pola wiadomości dziecka uruchomionego przez `delegate_task` lub `StartSession`, gdy dziecko było w grupie rodzica;
- takie dziecko miało fałszywy baner „This thread was moved here with limited access” z przyciskiem zdjęcia limitu, który serwer odrzucał;
- okno usuwało z listy `/tasks` sesje z drugiego komputera.

Granica: pułapem dziecka `agent serve` jest tryb rodzica z chwili uruchomienia, tak jak w T3 Code. Późniejsze zawężenie trybu rodzica nie zatrzymuje takiego dziecka. Zatrzymuje dziecko ACP z panelu Subagents.

Symulowane: model to skrypt, a drugi komputer to drugi katalog domowy na tym samym Macu. Ma własny `agent serve --tailnet` na adresie sieciowym, a atrapa `tailscale` podaje tożsamość. Protokół między nimi był prawdziwy. Drugiego fizycznego komputera nie użyto. Linuksa w tym przebiegu nie sprawdzono, zostaje macierz e2e w `tauri.yml`. `delegate-machine.e2e.ts` pomija Windows, bo atrapa `tailscale` jest skryptem POSIX.

Kontrole na tej samej rewizji: CLI 1157, 135, 3, 1 i 7 testów bez błędów (4 pominięte), `ade-tauri` 1632 bez błędów, `ade-core` 550 bez błędów, 6 pominiętych i 1 nieudany: `the_installed_codex_prints_the_committed_schema`, bo na Studio zainstalowano nowszego Codeksa 0.180.0 niż zapisany schemat. Tego schematu ta gałąź nie zmienia, a w CI bez Codeksa test niczego nie porównuje. Clippy z ostrzeżeniami jako błędami i `cargo fmt --check` bez uwag w obu projektach. Web: 2921 testów Vitest (2 pominięte), TypeScript, oxlint i oxfmt bez błędów.
