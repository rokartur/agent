# Instalatory i ich narzędzia

## DOC-01

Wiersz: DOC-01
Data: 2026-12-23
Rewizja: `7a2559bb` dla dokumentacji i testów instalatora, `df31be98` dla okna. ADE 0.1.138, Agent CLI 0.1.159. SHA-256 programu ADE `d4032f0c2466ae8bde3230af3d0022daa1ddb514a910c070510f3172416dc1b7`, zainstalowanego wydania CLI dla macOS `bb369f6b9e3d29ed28f90ab8a989e7ca58f4131ac7f9e98b1270992974367813`.
Test: `cargo test --locked --test install`, `onboarding.e2e.ts` w paczce, `a_line_with_quotes_and_a_pipe_runs_as_typed` (Windows), `the_installer_fills_in_tools_warns_about_a_failed_package_and_stops_on_a_wrong_checksum` (Windows).
Wynik: macOS i Linux przeszły z prawdziwym wydaniem i pakietami. `install.ps1` nie uruchomiono, bo nie ma tu Windows, a PowerShell 7 nie działa w Wine na Studio. Potwierdzi go `cli.yml`.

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

Obie funkcje PATH wycięto z kodu do osobnego programu testowego, zbudowano dla `x86_64-pc-windows-gnu` i uruchomiono w Wine 10.0. Katalog dopisany do `HKCU\Environment` trafił do PATH procesu, a `agent.exe` i `codex.cmd` zostały znalezione. Całego przejścia ekranu powitalnego na Windows nie uruchomiono. Na macOS `onboarding.e2e.ts` przeszedł w paczce, 14 prób.

Test Windows uruchamia polecenie z README w PowerShell 5.1 i 7. Serwerem wydania jest lokalny HTTP, a winget i Chocolatey są programami testowymi. Obejmuje `none`, `core`, `all`, brak zmiennej, komplet narzędzi, nieudane pakiety, brak obu menedżerów i złą sumę. Sprawdza też, że PATH użytkownika dostaje katalog raz, a wpisy `%ZMIENNA%` zostają. Pierwszeństwo narzędzi obok `agent.exe` opisuje [environment-w1.md](environment-w1.md#env-01).

Test na `windows-latest`: `the_installer_fills_in_tools_warns_about_a_failed_package_and_stops_on_a_wrong_checksum` i `a_tool_beside_the_agent_wins_over_path` w `cli.yml`, `a_folder_an_installer_saved_joins_the_path_once` i `a_path_with_two_agent_programs_lists_their_agents_installed_and_the_rest_with_an_install_command` w `ade.yml`, `a_line_with_quotes_and_a_pipe_runs_as_typed` i `WIN-26, WIN-30, WIN-31` z `onboarding.e2e.ts` w `tauri.yml`.
