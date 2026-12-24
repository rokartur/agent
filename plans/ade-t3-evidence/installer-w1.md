# Instalatory i ich narzędzia

## DOC-01

Wiersz: DOC-01
Data: 2026-12-23, CI dopisane 2026-12-24
Rewizja: CI `0e5d347d` i `1bd2e805`; nazwy pakietów Homebrew na gałęzi `ade-w5-proof`; próby na Studio `7a2559bb` dla dokumentacji i testów instalatora, `df31be98` dla okna. ADE 0.1.138, Agent CLI 0.1.159. SHA-256 programu ADE `d4032f0c2466ae8bde3230af3d0022daa1ddb514a910c070510f3172416dc1b7`, zainstalowanego wydania CLI dla macOS `bb369f6b9e3d29ed28f90ab8a989e7ca58f4131ac7f9e98b1270992974367813`.
Test: `cargo test --locked --test install`, `onboarding.e2e.ts` w paczce, `a_line_with_quotes_and_a_pipe_runs_as_typed` (Windows), `the_installer_fills_in_tools_warns_about_a_failed_package_and_stops_on_a_wrong_checksum` (Windows).
Wynik: częściowo potwierdzone. macOS i Linux przeszły z prawdziwym wydaniem i pakietami, a `install.ps1` przeszedł na `windows-latest`. Brakuje przebiegu ostatniego przypadku brzegowego: okno na Windows widzi katalog dopisany przez instalator bez restartu.

`site/install.sh` z tej gałęzi, prawdziwe pobieranie z GitHub, czysty kontener Ubuntu 24.04 ARM64:

- `none`: przybył tylko `agent`.
- `core`: doszły `git`, `bun`, `rg` i `fd`. `bash` i `grep` już były. PDF, obrazów, wideo i ssh nie ruszono.
- Bez zmiennej, czyli `all`: doszły też `pdftotext`, ImageMagick, `ffmpeg`, `ffprobe`, `yt-dlp`, `ssh`, `rsync` i Blood.
- Menedżer pakietów, który zawsze odmawia: dla każdego pakietu ostrzeżenie `could not install … automatically`, a na końcu działający `agent 0.1.159`.

macOS na Studio, osobny HOME i PATH tylko z katalogami systemu, więc bez Homebrew: `bun`, `rg`, `fd`, Blood i `agent` trafiły do `~/.local/bin` tego HOME. Dla PDF i wideo były ostrzeżenia, kod wyjścia 0. HOME usunięto.

Rozbieżności znalezione w tej serii:

- README podawało, że oba instalatory sprawdzają Git, Bash i grep. Od PR #582 na Windows są opcjonalne i `install.ps1` ich nie sprawdza. Poprawiono README i `docs/features.md`, instalator zostaje bez zmian.
- Okno na Windows proponowało i uruchamiało `curl … install.sh | sh` w cmd. Tego polecenia nie da się tam wykonać. Ekran powitalny i Ustawienia → Dostawcy podają teraz polecenie z `install.ps1`. Linia trafia do cmd bez zmiany cudzysłowów. Na macOS `onboarding.e2e.ts` potwierdził dotychczasowe polecenie w paczce.
- Na Windows okno nie widziało programu, który samo zainstalowało. `install.ps1` dopisuje katalog do PATH w rejestrze, a ADE szukało tylko w PATH odczytanym przy starcie, więc wiersz agenta wracał do kroku Install bez komunikatu. Po zakończeniu instalatora ADE dołącza teraz nowe katalogi z PATH użytkownika i komputera. Dotychczasowe zostają na początku.
- Lista agentów dla nowej sesji na Windows szukała pliku `agent` bez rozszerzenia, więc nie znajdowała `agent.exe` ani `codex.cmd`. Używa teraz tego samego wyszukiwania co Ustawienia → Dostawcy.
- Zmiana samego instalatora nie uruchamiała `cli.yml`. Teraz uruchamia.

Obie funkcje PATH wycięto z kodu do osobnego programu testowego, zbudowano dla `x86_64-pc-windows-gnu` i uruchomiono w Wine 10.0. Katalog dopisany do `HKCU\Environment` trafił do PATH procesu, a `agent.exe` i `codex.cmd` zostały znalezione. Na macOS `onboarding.e2e.ts` przeszedł w paczce, 14 prób.

Test Windows uruchamia polecenie z README w PowerShell 5.1 i 7. Serwerem wydania jest lokalny HTTP, a winget i Chocolatey są programami testowymi. Obejmuje `none`, `core`, `all`, brak zmiennej, komplet narzędzi, nieudane pakiety, brak obu menedżerów i złą sumę. Sprawdza też, że PATH użytkownika dostaje katalog raz, a wpisy `%ZMIENNA%` zostają. Pierwszeństwo narzędzi obok `agent.exe` opisuje [environment-w1.md](environment-w1.md#env-01).

macOS z Homebrew: `cli/tests/install.sh` sprawdza od 2026-12-24, że `all` prosi `brew` o `git`, `bash`, `grep`, `poppler`, `ffmpeg`, `yt-dlp`, `openssh` i `rsync`. Przeszedł na Studio, a `cargo test --locked --test install` dał 1/1. Program `brew` w teście tylko zapisuje wywołanie i odmawia, więc prawdziwej instalacji przez Homebrew nie było.

CI, wszystkie `ok`:

- Przebieg `cli.yml` 51427270678 na `0e5d347d` (`main`). `windows-latest`: `the_installer_fills_in_tools_warns_about_a_failed_package_and_stops_on_a_wrong_checksum` (PowerShell 5.1 i 7, uruchomiony z `--ignored`) i `a_tool_beside_the_agent_wins_over_path`. macOS i Linux: `dependency_modes_and_failed_downloads` (`none`, `core`, `all`, brak zmiennej, nieudane pakiety, zła suma bez zmiany programu).
- Przebieg `ade.yml` 51427270668 na `0e5d347d`, Windows: `a_folder_an_installer_saved_joins_the_path_once` i `a_path_with_two_agent_programs_lists_their_agents_installed_and_the_rest_with_an_install_command`.
- Przebieg `tauri.yml` 51427270660 na `0e5d347d`, Windows: `a_line_with_quotes_and_a_pipe_runs_as_typed`.
- Przebieg `win-check` 51465713445 (kod `1bd2e805`, Windows Server 2025): „WIN-26, WIN-30, WIN-31: a clean install opens the welcome page…” (polecenie z `install.ps1`), „WIN-32, WIN-34: a failing installer shows its output and Retry…”, „WIN-34: Cancel stops an install that is still running”, „WIN-33: the sign-in page opens only on a click…” i „WIN-35 Set up all runs one installer at a time…”. Na macOS i Linuksie te same przeszły w 51427270660. Instalator jest w nich programem testowym.

Nie sprawdzono: całej drogi na Windows od instalatora z ekranu powitalnego, który dopisuje katalog do PATH użytkownika, do wiersza agenta widzącego nowy program bez restartu. Osobno przeszły odczyt PATH z rejestru, jego dołączenie i wyszukiwanie programów. Całość sprawdza nowy test „DOC-01: on Windows a folder the installer adds to the saved PATH counts without a restart” z `onboarding.e2e.ts`. Działa tylko na runnerze CI z Windows, bo zmienia PATH użytkownika, i jeszcze nie był uruchomiony.
