# Katalogi kont agentów i start z Findera

## AGT-41

Wiersz: AGT-41

Data: 2026-12-23

Rewizja: 5fa61f17 (gałąź ade-w1-agents, baza d5e2b573), czyste drzewo. ADE 0.1.138, paczka debug Agent.app podpisana skryptem `ade/scripts/sign-tauri.sh`, SHA-256 programu `Contents/MacOS/ade-tauri` `2b1598e8f09167d9d201f250dd2cf8534133a2fb82bd128e80dc7558c87b4cb6`. CLI 0.1.159, SHA-256 `570a1b618dc884d7062e920a20f440865acf37297af4e9f6ca1fe4fed6e71a7e`. Mac Studio, macOS 27.3 ARM64. Odniesienie T3 Code 3f4e5a2.

Test: `ade/web/e2e/agent-lifecycle.e2e.ts` 10/10 w spakowanej aplikacji, w tym trzy testy AGT-41. Rust: `the_login_shell_environment_is_what_follows_the_marker` w `ade-core` i `providers::accounts::tests` w `ade-tauri`.

Wynik: Na macOS zaliczone wszystkie wymienione testy. Zostaje przebieg `providers::accounts::tests` na Windows w CI.

Kroki i to, co pokazał przebieg:

1. Trzy sesje Codex ruszyły naraz: na kontach `red` i `green` oraz na domyślnym loginie. Miały trzy procesy. Konta dostały `CODEX_HOME` w `~/.agents/app/accounts/Codex/red` i `.../green`, a domyślny login żadnego. Każdy wątek pokazał odpowiedź z własnego katalogu.
2. Dwa konta Claude Code dostały dwa katalogi `CLAUDE_CONFIG_DIR`. Zmiana konta w trakcie tury została odrzucona.
3. Aplikację uruchomiło Launch Services poleceniem `open -n`, czyli tak jak kliknięcie w Finderze. Jej procesem nadrzędnym był launchd (pid 1), a katalogiem roboczym `/`. Agent `gemini` leżał tylko w katalogu dopisanym do PATH w `.zshrc`. Aplikacja go znalazła, a jego proces dostał zmienną wyeksportowaną w tym samym pliku, mimo że plik wypisywał też powitanie.

Symulowane: agenci to skrypty mówiące ACP i protokołem Codex, a katalog domowy był jednorazowy. Kopia aplikacji miała własny identyfikator, żeby nie zmienić skojarzeń systemu, i po teście została wyrejestrowana. Nikt nie kliknął ikony ręcznie. Start z Findera dotyczy tylko macOS. Plik e2e pomija Windows, bo agenci są skryptami POSIX. Linuksa w tym przebiegu nie sprawdzono, zostaje macierz e2e w `tauri.yml`.

Kontrole na tej samej rewizji: CLI 1157, 135, 3, 1 i 7 testów bez błędów (4 pominięte), `ade-tauri` 1632 bez błędów, `ade-core` 550 bez błędów, 6 pominiętych i 1 nieudany: `the_installed_codex_prints_the_committed_schema`, bo na Studio zainstalowano nowszego Codeksa 0.180.0 niż zapisany schemat. Tego schematu ta gałąź nie zmienia, a w CI bez Codeksa test niczego nie porównuje. Clippy z ostrzeżeniami jako błędami i `cargo fmt --check` bez uwag w obu projektach. Web: 2921 testów Vitest (2 pominięte), TypeScript, oxlint i oxfmt bez błędów.
