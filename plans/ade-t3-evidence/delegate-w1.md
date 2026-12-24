# Delegowanie zadania na inny model, worktree i komputer

## AUTO-01

Wiersz: AUTO-01

Data: 2026-12-23, przebiegi CI dopisane 2026-12-24

Rewizja: 5fa61f17 (gałąź ade-w1-agents, baza d5e2b573), czyste drzewo. ADE 0.1.138, paczka debug Agent.app podpisana skryptem `ade/scripts/sign-tauri.sh`, SHA-256 programu `Contents/MacOS/ade-tauri` `2b1598e8f09167d9d201f250dd2cf8534133a2fb82bd128e80dc7558c87b4cb6`. CLI 0.1.159, SHA-256 `570a1b618dc884d7062e920a20f440865acf37297af4e9f6ca1fe4fed6e71a7e`. Mac Studio, macOS 27.3 ARM64. Odniesienie T3 Code 3f4e5a2.

Test: `ade/web/e2e/serve-tasks.e2e.ts` (trzy testy AUTO-01), `ade/web/e2e/delegate-machine.e2e.ts` (test AUTO-01) i `ade/web/e2e/child-sessions.e2e.ts` (test AUTO-01) w spakowanej aplikacji z prawdziwym CLI. CLI: `cli/tests/serve/handoff.rs`, testy `a_session_started_on_another_computer_is_listed_opened_and_stopped_from_tasks` i `a_started_session_is_no_moved_thread_and_takes_its_starters_mode_along_when_it_moves`.

Wynik: Na macOS zaliczone wszystkie wymienione testy. W CI przeszły na macOS i Linuksie, a zadania na tym samym komputerze także na Windows.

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

Symulowane: model to skrypt, a drugi komputer to drugi katalog domowy na tym samym Macu. Ma własny `agent serve --tailnet` na adresie sieciowym, a atrapa `tailscale` podaje tożsamość. Protokół między nimi był prawdziwy. Drugiego fizycznego komputera nie użyto. `delegate-machine.e2e.ts` pomija Windows, bo atrapa `tailscale` jest skryptem POSIX.

Przebiegi CI. macOS i Linux: `tauri.yml` 51427270660, main `0e5d347d`, paczka release. Windows: 51465713445, gałąź `ade-win-all`, głowa `716dc8eb` z kodem `1bd2e805`. Rust `ade-tauri` na trzech systemach także w 51427270660.

- „AUTO-01: a model cannot set delegate_task permissions”, „AUTO-01: delegate_task preserves the parent's ask mode”, „AUTO-01: delegate_task runs the child on another provider's model in its own worktree, with its own composer” i „AUTO-01 isolates a selected model and stops it when the parent narrows permissions”: przeszły na macOS, Linuksie i Windows.
- „AUTO-01: a task delegated to another computer is a child there, with its own composer and no more access”: przeszedł na macOS i Linuksie, na Windows pominięty.
- Oba testy z `cli/tests/serve/handoff.rs`: przeszły na macOS i Linuksie (`cli.yml` 51427270678). Na Windows ich nie ma, bo używają gniazd i skryptów POSIX.
- `ipc::children::tests::delegated_permissions_are_bounded_by_parent_snapshot_live_mode_and_policy`: przeszedł na macOS, Linuksie i Windows.

Nie sprawdzono: zadania wysłanego na drugi komputer z Windows ani drugiego fizycznego komputera.

Kontrole na rewizji z nagłówka: CLI 1157, 135, 3, 1 i 7 testów bez błędów (4 pominięte), `ade-tauri` 1632 bez błędów, `ade-core` 550 bez błędów, 6 pominiętych i 1 nieudany: `the_installed_codex_prints_the_committed_schema`, bo na Studio zainstalowano nowszego Codeksa 0.180.0 niż zapisany schemat. Tego schematu ta gałąź nie zmienia, a w CI bez Codeksa test niczego nie porównuje. Clippy z ostrzeżeniami jako błędami i `cargo fmt --check` bez uwag w obu projektach. Web: 2921 testów Vitest (2 pominięte), TypeScript, oxlint i oxfmt bez błędów.
