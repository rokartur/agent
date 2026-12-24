# Zmienne HOME, PATH i SHELL

Próby CLI na Mac Studio (macOS ARM64) i w kontenerze Debian 12 ARM64 z rg, fd, zsh i fish. Program dla Windows zbudowano krzyżowo i uruchomiono w Wine 10.0. Wine nie jest systemem Windows, dlatego te same testy uruchomił potem `cli.yml` na Windows Server 2025.

## ENV-01

Wiersz: ENV-01
Data: 2026-12-23, CI i katalog Homebrew dopisane 2026-12-24
Rewizja: CI `0e5d347d`; próba katalogu Homebrew na gałęzi `ade-w5-proof`, Agent CLI 0.1.161, macOS SHA-256 `a7b17c04ffb20d839da7a21de3662098dcc16a2fc4874e6bc3a52ac3854f0ae7`; próby z 2026-12-23 `6bc24967`, Agent CLI 0.1.159. SHA-256: macOS `c9a02d4cc886f82c2ecd202bb9ef97abe848949dd9a01ad689abfd4fbe6f33ed`, Linux `8e43cfa576b9485823cba26a702a7b72a3d139b9fe5b9a958efdc2762ac52cbe`, Windows GNU `c8461420721de226fbe939e0dc85164effe22d0d84c8407f4297e09c3de72a6e`.
Test: `cargo test --locked` w `cli/`, w tym `programs_are_found_on_path_and_a_missing_one_is_named`, `a_tool_beside_the_agent_wins_over_path`, `a_missing_home_stops_the_agent_before_it_writes`, `a_missing_home_is_the_profile_folder`, `deeper_files_are_listed_when_fd_is_on_path`, `tools::shell_snapshot::tests`, `missing_environment_does_not_opt_in_to_a_listener`.
Wynik: przeszło na macOS, Linuksie i Windows.

Kroki i wyniki:

- PATH z jednym katalogiem, w którym leżą programy testowe `rg`, `agy`, `muse`, `ffprobe` i `ffmpeg`. Prawdziwy `agent acp` pokazał modele z `agy` i `muse`. Glob zwrócił plik podany przez `rg`. Narzędzie Video uruchomiło `ffprobe`, a potem podało treść błędu z `ffmpeg`. Dziennik programów zawiera wszystkie pięć wywołań.
- PATH z pustym katalogiem. Modele Antigravity i Muse znikły, a lista Claude została. Video odpowiedziało `Cannot run ffprobe: … Install it: …`. Glob odpowiedział `Cannot run rg: …` na Linuksie i w Wine. Na macOS wynik zależy od `/opt/homebrew/bin`, który agent dokłada do PATH. Na Studio `rg` tam jest i przy tym samym pustym PATH Glob go uruchomił. Test wymaga teraz jednego albo drugiego wyniku, zależnie od tego, czy ten plik istnieje. Przebieg 51427270678 miał jeszcze starszą asercję.
- `fd` podpowiada pliki z podkatalogów tylko wtedy, gdy jest w PATH.
- Windows: programy obok `agent.exe` wygrały z programami z PATH. Bez `HOME` agent wziął konto z `.agents` w katalogu profilu i tam zapisał sesję.
- macOS i Linux: bez `HOME` program kończy się kodem 1 i komunikatem `HOME is not set.`. Nie wysłał zapytania i nie zapisał pliku.
- `agent service install` bez `PATH` kończy się komunikatem `PATH is not set.`. Sprawdzono to testem i w kontenerze z systemd, opisanym w [service-w1.md](service-w1.md#cli-06).
- `SHELL`: migawki Bash, zsh i fish przeszły na obu systemach. Próba w Debianie ujawniła błąd. Plik `/etc/zsh/zshrc` tworzy tam funkcję `run-help`, a zsh ma wbudowany alias o tej nazwie. Zapisane funkcje kończyły się błędem `parse error near '()'` i żadna funkcja użytkownika nie działała w narzędziu Bash. Migawka wyłącza teraz aliasy w tym procesie. Test `login_rc_is_silent_and_reusable` ma ten przypadek.

Symulowane: serwer modelu, programy testowe z `cli/tests/programs/stub.rs`, a w Wine także kompilator, który podstawiał gotowy program testowy.

CI, przebieg `cli.yml` 51427270678 na `0e5d347d` (`main`), wszystkie `ok`:

- Trzy systemy: `programs_are_found_on_path_and_a_missing_one_is_named`, `deeper_files_are_listed_when_fd_is_on_path`.
- `windows-latest`: `a_tool_beside_the_agent_wins_over_path`, `a_missing_home_is_the_profile_folder`.
- macOS i Linux: `a_missing_home_stops_the_agent_before_it_writes` (`HOME is not set.`), `missing_environment_does_not_opt_in_to_a_listener` (`PATH is not set.`) oraz cztery testy `tools::shell_snapshot::tests`: `login_rc_is_silent_and_reusable`, `bash_restores_extended_globs_before_parsing_functions`, `fish_exports_path`, `stuck_login_times_out`.

Studio, 2026-12-24: `cargo test --locked --test acp programs_are_found_on_path_and_a_missing_one_is_named` z nową asercją przeszedł, 1/1.
