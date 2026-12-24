# Powłoka narzędzia i poleceń `!`

Próby wykonano na Mac Studio (macOS ARM64) w kopii gałęzi `ade-w1-shell`. Każda próba okna miała własny katalog domowy, prawdziwy proces `agent serve` i prawdziwe powłoki. Symulowany był tylko serwer modelu: lokalny serwer HTTP z przygotowanymi odpowiedziami. Próby na Linuksie i Windows wykonało CI. Przebiegi są wymienione w obu sekcjach.

## DYN-02

Wiersz: DYN-02
Data: 2026-12-23, CI dopisane 2026-12-24
Rewizja: CI `0e5d347d` i `1bd2e805`; próby na Studio `50257772`, ADE 0.1.138, Agent CLI 0.1.159. Paczka `Agent.app` zbudowana jako debug z podpisem lokalnym. SHA-256 programu ADE `307e0115504cf8f9a441d4039d22e4be18e3cad78908411e6a0d267bc29339ac`, programu CLI `d2403ee0b9c49e629363d5c3edfdb5212a087ee399ca7056f99d3a397794acbe`.
Test: `bunx playwright test e2e/serve-shell.e2e.ts e2e/serve-follow-ups.e2e.ts e2e/serve-dynamic.e2e.ts` na porcie 41000.
Wynik: przeszło na macOS, Linuksie i Windows. Na Studio 23 próby zaliczone, 5 pominiętych. Pominięte to warianty Windows z `serve-shell.e2e.ts`, które przeszły na Windows.

Te same trzy pliki przeszły ponownie na końcowej paczce gałęzi `df31be98` (ADE `d4032f0c2466ae8bde3230af3d0022daa1ddb514a910c070510f3172416dc1b7`, CLI `757af4e429572fc863d896a3f190af51fdf610f66af71dd1d20894f1dae88b56`): 23 próby zaliczone, 5 pominiętych.

Potwierdzono:

- `!polecenie` pokazuje przegląd, uruchamia polecenie po zatwierdzeniu, a jego wynik trafia do następnego promptu. `!!polecenie` pokazuje wynik tylko w oknie. Model nie dostał ani treści, ani nazwy pliku z drugiego polecenia.
- Sam `!` czyści pole i nie otwiera przeglądu. Nie wywołuje powłoki ani modelu.
- W trakcie tury oba polecenia czekają. Do jej końca `picked.txt` jest pusty, potem ma dwa wiersze w kolejności wysłania. Sprawdzono to w kompozytorze i w terminalu tej samej sesji.
- Bez zaufania do projektu, po dodaniu reguły odmowy między przeglądem a zatwierdzeniem i na połączeniu zarządzanym polecenie się nie uruchamia.

Historia: przebieg `tauri.yml` 51143357122 na Windows, commit `bec6dd7f`. Przeszło sześć prób DYN-02 z `serve-follow-ups.e2e.ts` (odmowa bez zaufania, nieudane polecenie, zwykłe przyciski, odmowa po przeglądzie, połączenie zarządzane, ponowne połączenie). Nie przeszły dwie próby kolejki: `serve-follow-ups.e2e.ts:157` i `serve-dynamic.e2e.ts:267`. Obie zatrzymały się na porównaniu treści `picked.txt`. W cmd `echo apples>> picked.txt && …` zapisuje do pliku także odstęp sprzed `&&`. Testy piszą teraz `(echo apples)>> picked.txt && …`, co w cmd i w Bash daje ten sam wiersz bez odstępu. Asercji nie zmieniono.

CI, macOS i Linux: przebieg `tauri.yml` 51427270660 na `0e5d347d`. Windows: przebieg `win-check` 51465713445 (kod `1bd2e805`, Windows Server 2025). Na każdym z trzech systemów przeszły:

- `serve-dynamic.e2e.ts`: „DYN-02: terminal shell escapes wait for the active turn and only a single bang shares output”. Sprawdza `!`, `!polecenie` i `!!polecenie` w terminalu. Na Windows ustawienie `shell` ma tu wartość `cmd`, a polecenie używa `type`.
- `serve-follow-ups.e2e.ts`: „DYN-02 and KEY-01: queued local shell commands require individual review, share only ! and show both results” (także sam `!` w kompozytorze), „DYN-02: untrusted local projects refuse shell escapes without falling through to a model”, „… a direct send click shows a review and a failed command shows its output”, „… ordinary controls and untrusted form submissions cannot request a command”, „… a project denial installed between preview and approval prevents execution”, „… even an explicit local-shell offer is refused over a managed connection”, „… command tickets stay on the original connection and expire on reconnect”.

Windows, powłoka z ustawienia: pięć prób „SET-30 and DYN-02” z `serve-shell.e2e.ts` przeszło w tym samym przebiegu. Uruchamiają `!` w powłoce wybranej w ustawieniach poleceniem, które daje oczekiwany wynik tylko w niej, i sprawdzają ten wynik w następnym żądaniu do modelu. Model jest wszędzie testowym serwerem HTTP.

## SET-30

Wiersz: SET-30
Data: 2026-12-23, CI dopisane 2026-12-24
Rewizja: CI `0e5d347d` i `1bd2e805`; próby na Studio `50257772`, ADE 0.1.138, Agent CLI 0.1.159. Te same programy co w DYN-02: ADE `307e0115504cf8f9a441d4039d22e4be18e3cad78908411e6a0d267bc29339ac`, CLI `d2403ee0b9c49e629363d5c3edfdb5212a087ee399ca7056f99d3a397794acbe`.
Test: `cargo test --locked` w `cli/`, `cargo xwin clippy --target x86_64-pc-windows-msvc --all-targets --locked -- -D warnings` oraz próba `e2e/serve-shell.e2e.ts` w spakowanej aplikacji.
Wynik: 1301 testów CLI przeszło, 4 pominięte (mają `#[ignore]`). Clippy dla Windows przeszło, więc kod i testy tej platformy się kompilują. Próba okna na macOS i Linuksie przeszła. Na Windows pięć prób okna przeszło po trzy razy w przebiegu `win-check` 51414017552 i ponownie w pełnym przebiegu 51465713445, a test z `cli/tests/acp.rs` przeszedł w `cli.yml` 51427270678.

Dotąd model zawsze dostawał narzędzie `Bash`, a pod PowerShellem i cmd zmieniał się tylko opis. Teraz nazwa w żądaniu to `Bash`, `PowerShell` albo `Cmd`, zależnie od powłoki, z którą wystartował proces. Tę samą nazwę mają opisy innych narzędzi, prompt systemowy i `--tools`. Zamiana odbywa się w jednym miejscu, przy wysyłaniu żądania i odbiorze odpowiedzi (`cli/src/api/request.rs`). Zapis sesji, zdarzenia, haki `PreToolUse` i wtyczki nadal używają nazwy `Bash`.

- `the_shell_tool_goes_out_under_the_active_shells_name_and_its_calls_come_back_as_bash` sprawdza dla wszystkich czterech powłok listę narzędzi, wywołania w historii i odpowiedź. Narzędzie powłoki nie trafia też do narzędzi ładowanych na żądanie.
- `the_model_calls_the_shell_tool_by_the_name_of_the_shell_the_process_started_with` (`cli/tests/acp.rs`) uruchamia program `agent`. Fałszywy model wywołuje narzędzie po nazwie, a test sprawdza wynik polecenia. Potem zmienia `shell` w pliku: ten sam proces zostaje przy starej nazwie, a po restarcie ta sama sesja ma nową, także dla dawnych wywołań. Reguła odmowy `Bash(forbidden*)` działa w każdej powłoce. Na macOS przeszedł wariant `auto` i `cmd`, w którym zawsze zostaje Bash. Na Windows test przechodzi kolejno przez bash, powershell, pwsh, cmd i auto.
- `e2e/serve-shell.e2e.ts` na macOS: mimo `shell: "cmd"` w pliku narzędzie i `!` działały w Bash przed restartem aplikacji i sesji oraz po nim, a ustawienia nie pokazały wyboru powłoki.

CI:

- Przebieg `cli.yml` 51427270678 na `0e5d347d` (`main`), `windows-latest`: `the_model_calls_the_shell_tool_by_the_name_of_the_shell_the_process_started_with` (prawdziwe bash, powershell 5, pwsh 7, cmd i auto), `the_shell_tool_goes_out_under_the_active_shells_name_and_its_calls_come_back_as_bash`, `auto_prefers_git_then_pwsh_then_inbox_powershell` i `system32_alone_has_no_git_bash_or_pwsh`. Pierwsze trzy przeszły też na macOS i Linuksie.
- Przebieg `win-check` 51465713445 (kod `1bd2e805`, Windows Server 2025): pięć prób „SET-30 and DYN-02: … chosen in Settings replaces … once the session restarts” (powershell po auto, pwsh po powershell, cmd po pwsh, bash po cmd, auto po bash).
- Przebieg `tauri.yml` 51427270660 na `0e5d347d`, macOS i Linux: „SET-30: macOS and Linux keep Bash whatever `shell` says and offer no choice of it”.

Pięć prób „SET-30 and DYN-02” z `serve-shell.e2e.ts` na Windows: każda wybiera powłokę w Ustawienia → Ogólne dla zakresu „This device” (strona otwiera się dla projektu czatu, gdzie powłoka jest tylko do odczytu), sprawdza, że trwająca sesja zostaje przy poprzedniej, zamyka aplikację i serwer sesji, a po ponownym otwarciu sprawdza nazwę narzędzia, wynik wywołania modelu i wynik `!` w nowej powłoce. Na obrazie CI jest Git, więc `auto` wybiera Bash. Kolejność Git Bash, PowerShell 7, Windows PowerShell 5.1 sprawdza osobno `auto_prefers_git_then_pwsh_then_inbox_powershell`, bez uruchamiania powłok, a `system32_alone_has_no_git_bash_or_pwsh` pokazuje na Windows, że bez Git i PowerShell 7 żadna z tych dwóch powłok nie jest znajdowana. Sesji `auto` na komputerze bez Git nie uruchomiono.
