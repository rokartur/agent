# Inne komputery: Tailscale, SSH, hasło i kod (fala 1)

Wiersze HOST-02, HOST-06 i HOST-07. Punkt odniesienia: T3 Code `3f4e5a21` (`docs/user/remote-access.md`, `apps/desktop/src/ssh/DesktopSshEnvironment.ts`, `DesktopSshPasswordPrompts.ts`, `packages/ssh/src/*`).

Pakiet na macOS: `Agent.app` 0.1.138 (build debug, podpis lokalny z `ade/scripts/sign-tauri.sh`), Mac Studio. SHA-256 `Contents/MacOS/ade-tauri`: `1a1ded46bba0a8f61a089e550caa9eb21de6a43ace4ab07e496b575c10d9106b`. Pakiet na Linux arm64: `ADE-linux-aarch64.tar.gz`, SHA-256 `6642a6130071012b3617775c61c53822211d867440c88cc9735277c5c1a6c9ef`: to pakiet z pierwszego z dwóch przebiegów na Linuksie, zbudowany tuż przed rewizją `e31f406d`, bez komunikatu o powodzie rozłączenia w wątku. Pakietu z drugiego przebiegu, już z `e31f406d`, nie ma: usunięto go razem z plikami roboczymi, zanim zapisano jego sumę.

Co jest zasymulowane we wszystkich trzech wierszach:

- Tailscale: `tailscale` w PATH jest skryptem, który podaje stan z pliku i odpowiada na `whois`; każde inne polecenie kończy się błędem. Listener, sesje i ich protokół są prawdziwe, a adres drugiego komputera to lokalne przekazanie z innego adresu źródłowego. Dwóch maszyn w prawdziwym tailnecie nie było.
- Na macOS `launchctl` jest skryptem, który uruchamia program z prawdziwego plist. W kontenerze systemd jest prawdziwy.
- Nie było prawdziwego konta ani płatnego wywołania; model jest skryptowanym serwerem HTTP. Każdy test ma własny tymczasowy HOME.

Powtórka po poprawkach z recenzji ([outside-agents-w1.md](outside-agents-w1.md#poprawki-po-recenzji)), 2026-12-23, na źródłach rewizji `56e47701`, pakiet macOS o SHA-256 `501f70a1e36637fc2075f730d8cdc74b555eb0b8593adff4d5fdbce18966da85`: `ssh-host.e2e.ts` 3 z 3 z nową linuksową kompilacją `cli/`, `environment-handoff` 11 z 11, `environments.e2e.ts` 8 przeszło i 2 pominięte (HOST-02 bez Tailscale i test dla Windows). Poprawki nie zmieniły kodu tych wierszy poza tym, że aplikacja podłącza się przy starcie do trwających sesji na tym komputerze i czeka na listę modeli przed pierwszą wiadomością. Kontenera z Ubuntu dla HOST-02 nie powtórzono.

Przebiegi, 2026-12-23, na źródłach rewizji `e31f406d`:

- `ssh-host.e2e.ts` 3 z 3, z linuksową kompilacją `cli/` w `ADE_E2E_LINUX_AGENT`. Ten plik wymaga Dockera, więc CI go pomija.
- `environments.e2e.ts` 8 przeszło, 2 pominięte (HOST-02 bez Tailscale i test dla Windows). Sąsiednie `client-access`, `linked-hosts`, `preview-ports` i `environment-handoff`: 25 z 25. `serve` i `side-chat-serve`: 44 z 44.
- Linux, kontener Ubuntu 24.04 arm64 bez sieci: `environments.e2e.ts` w obu przebiegach 2 przeszły, 8 pominiętych (testy z zasymulowanym tailnetem są tylko dla macOS).
- `cargo test -p ade-tauri -p ade-core -p ade --locked`: 1656, 550 i 270 przeszło. Jeden test `ade-core` nie przeszedł: `agents::codex::tests::the_installed_codex_prints_the_committed_schema`, bo na Studio zaktualizowano zainstalowanego Codeksa; ta zmiana nie dotyka jego kodu. vitest: 2919 przeszło, 2 pominięte. `clippy -D warnings`, `cargo fmt --check`, `oxlint`, `oxfmt --check` i `tsc`: bez uwag.
- Windows: `cargo xwin clippy -p ade-tauri --all-targets` dla `x86_64-pc-windows-msvc` kompiluje cały kod aplikacji i testów, bez błędów i bez ostrzeżeń w plikach pytań `ssh`. Niczego tam nie uruchomiono.

## HOST-02

**Host bez Tailscale pokazuje instrukcję zamiast pustej listy**

Wiersz: HOST-02

Data: 2026-12-23

Rewizja: `e31f406d`

Test: e2e `environments.e2e.ts` „HOST-02: without Tailscale both pages say how to install it instead of showing an empty list or address” (Linux), `client-access.e2e.ts` „HOST-02: MagicDNS suggests only this computer’s address, with no change until Add address” i testy listenera z grupy „on a simulated tailnet” (macOS).

Porównanie: sekcje Tailscale w `docs/user/remote-access.md` wobec Ustawienia → Udostępnianie i Ustawienia → Środowiska.

Luka przed zmianą: przy braku Tailscale strona Środowisk pisała tylko „No other computer yet. Add one by its Tailscale name”, czyli radziła coś, czego nie dało się zrobić.

Kroki:

1. W kontenerze Ubuntu 24.04, w którym nie ma Tailscale, otworzyć Ustawienia → Środowiska i odświeżyć.
2. Przejść do Ustawienia → Udostępnianie i wybrać „Find Tailscale HTTPS address”.
3. Na macOS, z zasymulowanym Tailscale: stan `Stopped`, potem `Running`, „Find…”, „Add address”.
4. Na macOS: włączyć listener na tym komputerze i na drugim, uruchomić tam sesję, zatrzymać listener.

Wynik: przeszło.

- Środowiska: stan „Tailscale not installed”, a w miejscu listy instrukcja z adresem tailscale.com/download. Udostępnianie: „Install Tailscale on this computer and sign in to use MagicDNS.”, pole adresu zostaje puste.
- Test Linuksowy jest na Studio pomijany, bo jest tam aplikacja Tailscale, którą Agent znajduje także poza PATH. Dlatego przebieg zrobiono w kontenerze.
- Samo znalezienie adresu MagicDNS niczego nie włącza; adres dochodzi po „Add address”.

Zakres: `tailscale serve` uruchamia właściciel. T3 Code robi to samo za niego (`--tailscale-serve`, `t3 pair --tailscale`); w Agencie wyklucza to ADR 0009. Wiersz już podaje odpowiednik `agent serve --tailnet` i `agent connect` (ADR 0002).

## HOST-06

**Hosty z `~/.ssh/config`, `user@host` i alias, instalacja od zera, przekazany port**

Wiersz: HOST-06

Data: 2026-12-23, przebiegi CI i x86_64 dopisane 2026-12-24

Rewizja: `e31f406d`

Test: e2e `ssh-host.e2e.ts` „HOST-06, HOST-07: a host with nothing on it is signed in to with a password, set up, used and stopped” i „HOST-06: a system without a release is named by the check and refused before anything is downloaded”; `environments.e2e.ts` „another computer is checked and set up over ssh with its key confirmed, serves sessions over the tailnet, and is stopped again”; Rust `environments::ssh::tests::*`, `browser::preview::tests::*`.

Porównanie: `DesktopSshEnvironment.ts` i `packages/ssh` wobec `ade/tauri/src/environments/ssh.rs`. Runtime T3 (`~/.t3/runtime`) to tu `agent` w `~/.local/bin` z `site/install.sh`.

Host: kontener Ubuntu 24.04 arm64 (`ade/web/e2e/ssh-host/Dockerfile`) z OpenSSH za PAM, systemd i bez `agent`. `curl` na hoście jest skryptem: podaje `site/install.sh` z tego repozytorium oraz linuksową kompilację `cli/` z sumą kontrolną, w miejsce strony i wydania na GitHubie. System hosta `pear` podaje skrypt `uname` (`Linux riscv64`).

Kroki:

1. Dodać `orchard@127.0.0.1`. W konfiguracji użytkownika są `RemoteCommand` i `LocalForward`.
2. „Check”, „Set up…”, nowa sesja na tym hoście, „Stop listener…”, „Forget”.
3. Dodać alias `pear`, „Check”, „Set up…”.
4. Otworzyć w przeglądarce port 6789 hosta `grove` przez prawdziwy `ssh -W` (kroki logowania w HOST-07), potem port 6790, na którym nic nie słucha.

Wynik: przeszło.

- Na czystym hoście „Set up…” pobrało instalator, sprawdziło sumę, zainstalowało `agent` w `~/.local/bin`, a `systemctl --user` pokazało usługę `agent-tailnet` jako `active` i `enabled`, z `linger`. Sesja z okna działała na hoście, a odpowiedziała na niej atrapa modelu słuchająca tylko tam. Po „Stop listener…” sesja działa dalej, a nowe nie są przyjmowane.
- Sesja na innym komputerze pracuje w tym samym folderze co tutaj. Gdy go tam nie ma, wątek mówi „`<folder>` is not on localhost.”, a po założeniu folderu i „Reconnect” działa. Wcześniej okno pisało tylko „Disconnected”.
- `RemoteCommand` i przekierowania z konfiguracji użytkownika nie zmieniają tego, co się wykonuje. Wcześniej `RemoteCommand` zastąpiłby skrypt Agenta.
- Brzeg „nieobsługiwana platforma”: „Check” kończy się „Linux riscv64: agent has no release for this system, so it cannot be set up. Choose macOS or Linux on arm64 or x86_64.”, wiersz ma stan „Unsupported system”. „Set up…” kończy się „Unsupported Agent host (Linux riscv64). … Nothing was downloaded.”, a w folderze hosta nic nie powstało, także dziennik `curl`.
- Przekazany port otworzył stronę z hosta. Port bez serwera daje stronę 502 „Nothing answers on port 6790 of grove. Start the server there, then reload.”; wcześniej połączenie po prostu się zamykało.

Różnice wobec T3 Code: sesje nie idą tunelem SSH, tylko przez tailnet (ADR 0002). SSH służy do instalacji, sprawdzenia, restartu i zatrzymania oraz do podglądu wybranego portu.

Przebiegi CI. macOS i Linux: `tauri.yml` 51427270660, main `0e5d347d`. Windows: 51465713445, gałąź `ade-win-all`, kod `1bd2e805`.

- „another computer is checked and set up over ssh with its key confirmed, serves sessions over the tailnet, and is stopped again”: przeszedł na macOS, poza nim pominięty.
- „HOST-07: on Windows the window answers its ssh, and HOST-06: a system without a release is named by the check”: przeszedł na Windows z prawdziwymi `ssh.exe` i `sshd.exe`.
- `environments::ssh::tests::*`: przeszły na macOS i Linuksie, w tym `unsupported_hosts_are_rejected_before_download`.
- `dependency_modes_and_failed_downloads` (`site/install.sh` z wydaniem podstawionym): przeszedł na Linuksie x86_64 i macOS arm64 (`cli.yml` 51427270678).
- `ssh-host.e2e.ts` CI pomija, bo wymaga Dockera i `ADE_E2E_LINUX_AGENT`. Na Studio przeszedł 3/3 na `e31f406d` i `56e47701`.

x86_64, 2026-12-24, Studio, drzewo `5c428a19`. Prawdziwy `site/install.sh` pobrał prawdziwe wydanie 0.1.161 z GitHuba do pustego katalogu domowego, a zainstalowany `~/.local/bin/agent` odpowiedział „agent 0.1.161”:

- Linux x86_64, użytkownik `orchard` w kontenerze `linux/amd64`: SHA-256 `4745a691c87d83b1e3527f0b880d32f1848ff833f9ba795af22060077f98559d`, taki jak w `SHA256SUMS` wydania.
- macOS x86_64 pod Rosettą (`arch -x86_64`, `uname` podaje `Darwin x86_64`): SHA-256 `fe3e6321aa946f9a427ade8c7de97c0d710d8962826e8d50ff315f490e65b6b4`, plik Mach-O x86_64.

Nie sprawdzono: całego „Set up…” przez SSH na hoście x86_64. Próba `ssh-host.e2e.ts` na emulowanym kontenerze `linux/amd64` nie przeszła (0/3): dziennik systemd nie powstał, a logowanie przekraczało limit czasu `ssh`. Do instalacji test nie doszedł, więc o niej nic nie mówi. Prawdziwego komputera z procesorem Intel też nie użyto.

## HOST-07

**Hasło, kod, wspólne połączenie, rozłączanie i aplikacja na tym samym hoście**

Wiersz: HOST-07

Data: 2026-12-23, CI dopisane 2026-12-24

Rewizja: `e31f406d`, powtórka `56e47701`; CI `0e5d347d` i `1bd2e805`

Test: e2e `ssh-host.e2e.ts` „HOST-06, HOST-07: a host with nothing on it is signed in to with a password, set up, used and stopped” i „HOST-07: a host that also wants a code asks in the window, once when the user keeps a ControlMaster”; `environments.e2e.ts` „HOST-07: SSH prompts separately for a password and a verification code, cancellation clears the fields”, „HOST-07: the desktop app on a host set up over ssh leaves its listener, session and clients alone, and a newer listener stays with the way to update”; Rust `environments::jobs::tests::*`, `environments::askpass::*`.

Porównanie: `SshPasswordPromptDialog.tsx` i `DesktopSshPasswordPrompts.ts` wobec `environment-job.tsx` i `environments/askpass.rs`.

Kroki:

1. `sshd` w kontenerze z hasłem (`orchard`): złe hasło dwa razy, „Decline”, złe i dobre hasło.
2. `sshd` z PAM, który pyta o hasło, a potem o kod TOTP (`grove`, `pam_google_authenticator`): „Decline” przy kodzie, zły kod, dobry kod.
3. Podgląd portu bez zalogowania, potem logowanie `ssh -M` jak w terminalu użytkownika, podgląd portu i „Check”, `ssh -O exit` i jeszcze raz „Check”.
4. Alias z `ControlMaster auto` i `ControlPersist 60`: dwa razy „Check”.
5. „Stop listener…” i „Forget”. Przeszukać zdarzenia zadań i pliki HOME pod kątem hasła.
6. Na macOS: z laptopa skonfigurować drugi komputer przez SSH i rozmawiać w sesji na nim. Uruchomić zbudowaną aplikację na HOME tego komputera, wysłać z laptopa wiadomość, zamknąć aplikację, wysłać następną.
7. Podstawić listener, który odpowiada nowszym protokołem i wersją 9.0.0. Odświeżyć.

Wynik: przeszło.

- Pytania przychodzą osobno i z treścią od `ssh` („Password:”, „Verification code:”). Dwa złe hasła kończą próbę: „The host refused the sign-in. Nothing was run there.”.
- „Decline” przy haśle albo kodzie kończy próbę od razu. Test wykrył, że wcześniej `ssh` wysyłał wtedy puste hasło, które host liczył jako nieudane logowanie, i pytał drugi raz. Odmowa hasła do klucza nadal pomija tylko ten klucz.
- Gdy użytkownik trzyma otwarte połączenie główne z własnej konfiguracji, „Check” o nic nie pyta, a podgląd portu działa. Bez niego podgląd pokazuje stronę 502, która mówi, jak się zalogować. Agent sam nie zakłada połączenia głównego.
- Hasła nie ma w zdarzeniach zadań ani w żadnym pliku.
- Brzeg „desktop na hoście z serwerem z SSH”: listener i proces sesji mają po starcie i zamknięciu aplikacji te same PID, aplikacja widzi tę sesję i pokazuje działający listener, a laptop dostał odpowiedzi przed, w trakcie i po. Przejęcia nie ma, bo listener nie używa katalogu aplikacji `~/.agents/app`; klienci nie muszą się łączyć ponownie.
- Brzeg „nowszy serwer zostaje z instrukcją”: wiersz mówi „Update this computer to v9.0.0 with `agent update`.”, a na hoście nic nie zostało uruchomione. Nowszy listener jest atrapą odpowiadającą jedną linią protokołu.

Windows: `ssh` nie ma tam FIFO ani skryptu, więc pytania obsługuje sam plik aplikacji przez połączenie lokalne z kluczem (`environments/askpass/windows.rs`). Potwierdziły to:

- E2e „HOST-07: on Windows the window answers its ssh, and HOST-06: a system without a release is named by the check”, zaliczone w przebiegu `tauri.yml` 51427270660 na `0e5d347d` i w przebiegu `win-check` 51465713445 (kod `1bd2e805`, Windows Server 2025). Prawdziwe `ssh.exe` i `sshd.exe` z Windows pytają w oknie o klucz hosta i hasło klucza prywatnego. Odmowa zaufania kończy próbę („Nothing was run there”) bez wpisu w `known_hosts`, a hasła nie ma w żadnym pliku `~/.agents`.
- `environments::askpass::windows::tests::a_program_without_the_key_asks_nothing_and_after_the_run_nobody_answers` i `…::an_answer_reaches_the_helper_that_asked_once_and_a_decline_gives_it_none` na `windows-latest` w 51427270660. Tam też cztery testy `environments::askpass::unix` i `environments::jobs::tests::*` na macOS i Linuksie.

CI na macOS, 51427270660: przeszły „HOST-07: SSH prompts separately for a password and a verification code, cancellation clears the fields” i „HOST-07: the desktop app on a host set up over ssh leaves its listener, session and clients alone, and a newer listener stays with the way to update”.

`ssh-host.e2e.ts` CI pomija wszędzie, bo wymaga Dockera i `ADE_E2E_LINUX_AGENT`. Dowodem na hasło, kod TOTP i `ControlMaster` są przebiegi na Studio z prawdziwym `sshd` w kontenerze.

Nie sprawdzono: hasła konta i kodu 2FA z okna na Windows (pytanie idzie tą samą drogą co hasło klucza) oraz całego dialogu w oknie na Linuksie, gdzie przeszły tylko testy Rust.
