# Środowiska, hosty i usługa w tle (T3-148 do T3-154)

## Zakres i decyzja

Widok i warstwa aplikacji dla środowisk działają bez konta i bez przekaźnika. Źródłem zasad pozostaje Agent CLI i [ADR 0002](../../docs/adr/0002-remote-sessions-over-tailscale.md): sesja trafia na inny komputer wyłącznie przez `agent connect`, po tailnecie, a listener (`agent serve --tailnet`) wpuszcza tylko nieotagowane urządzenia zalogowane tym samym loginem Tailscale. ADE niczego w tej regule nie rozstrzyga ani nie powiela. Czyta to, co zgłaszają CLI i Tailscale, zmienia cztery klucze `~/.agents/settings.json`, które czyta CLI (`environments`, `default_environment`, `serve_tailnet`, pośrednio `tailnet_port`), i uruchamia `agent service`.

SSH i WSL są **drogą administracyjną**, a nie transportem sesji. Służą do sprawdzenia hosta, zainstalowania tam agenta i listenera, restartu i zatrzymania listenera. Strumień sesji nigdy nie idzie przez `ssh`, więc nie ma przekierowań portów ani tuneli. To świadoma różnica wobec T3 Code, gdzie SSH przenosi ruch przez port forwarding.

Czego kod nie robi, niezależnie od danych wejściowych:

- nie otwiera żadnego portu i niczego nie wystawia domyślnie. Listener jest wyłączony, dopóki użytkownik nie potwierdzi planu, a wtedy nasłuchuje tylko na adresach Tailscale tego komputera;
- nie uruchamia `tailscale up`, `serve`, `funnel` ani `set`. Wywołuje wyłącznie `tailscale status --json`;
- nie używa T3 Connect, kodów parowania, tokenów ani linków;
- nie osłabia weryfikacji klucza hosta. Każde wywołanie `ssh` dostaje `StrictHostKeyChecking=ask`, podane w wierszu poleceń, więc wygrywa z `~/.ssh/config`.

## Pliki

| Plik | Zawartość |
|---|---|
| [`ade/tauri/src/environments.rs`](../../ade/tauri/src/environments.rs) | Stan `Environments`, typy widoku, 21 poleceń Tauri, plan i bilet, wykonanie akcji, rozmieszczanie sesji, widok przeniesienia. |
| [`environments/config.rs`](../../ade/tauri/src/environments/config.rs) | Zapis kluczy CLI w `settings.json` pod blokadą CLI (`settings.json.lock`), atomowo, z trybem 0600 i zachowaniem nieznanych kluczy. Rekordy tego urządzenia w `~/.agents/app/environments.json`: nazwa, ikona, droga, waga, obecność, wynik ostatniego sprawdzenia. |
| [`environments/tailscale.rs`](../../ade/tauri/src/environments/tailscale.rs) | Odczyt `tailscale status --json` i ocena urządzeń tą samą regułą co listener. |
| [`environments/ssh.rs`](../../ade/tauri/src/environments/ssh.rs) | Walidacja celu, odczyt hostów z `~/.ssh/config` (z `Include`), wymuszone opcje, skrypty sprawdzenia, instalacji i usługi. |
| [`environments/askpass.rs`](../../ade/tauri/src/environments/askpass.rs) | Pytania `ssh` (klucz hosta, hasło, kod 2FA) przez `SSH_ASKPASS` i FIFO. Tylko Unix. |
| [`environments/jobs.rs`](../../ade/tauri/src/environments/jobs.rs) | Zadania z numerowanymi zdarzeniami, limitem czasu, anulowaniem i redakcją wyjścia. |
| [`environments/wsl.rs`](../../ade/tauri/src/environments/wsl.rs) | Lista dystrybucji (`wsl.exe --list --verbose`, UTF-16) i polecenie dla dystrybucji. |
| [`environments/place.rs`](../../ade/tauri/src/environments/place.rs) | Wagi i wybór komputera dla nowej sesji. |
| [`ade/web/src/environment-ipc.ts`](../../ade/web/src/environment-ipc.ts), [`environment-bindings.ts`](../../ade/web/src/environment-bindings.ts) | Wywołania poleceń i typy wygenerowane z Rusta. |
| [`environment-page.tsx`](../../ade/web/src/environment-page.tsx) | `EnvironmentsSettings` (treść do Settings) i `EnvironmentsPage` (samodzielna strona). |
| [`environment-add.tsx`](../../ade/web/src/environment-add.tsx), [`environment-job.tsx`](../../ade/web/src/environment-job.tsx) | Dodawanie (Tailscale, SSH, WSL), zmiana nazwy i ikony, potwierdzenie planu, okno zadania z pytaniami `ssh`. |
| [`environment-picker.tsx`](../../ade/web/src/environment-picker.tsx) | `EnvironmentPicker` dla okna `/env`. |
| [`environment-handoff.tsx`](../../ade/web/src/environment-handoff.tsx) | `HandoffDialog` dla „Continue on another machine…”. |
| [`environment-route.tsx`](../../ade/web/src/environment-route.tsx) | `EnvironmentsRoute`: gotowe spięcie strony, pickera i przeniesienia pod jedną trasę. |
| [`environment-model.ts`](../../ade/web/src/environment-model.ts), [`environment-icons.tsx`](../../ade/web/src/environment-icons.tsx) | Słowa stanu bez Reacta (testowane osobno) i własne ikony SVG. Żaden plik Iconly nie trafił do repozytorium. |
| [`ade/web/e2e/environments.e2e.ts`](../../ade/web/e2e/environments.e2e.ts) | Testy end to end z izolowanym harnessem. |

## Jak podłączyć

W czasie pracy wszystkie poniższe zmiany zastosowałem wyłącznie w kopii na Studio. We wspólnym checkoutcie nie zmieniłem żadnego pliku spoza swojej grupy.

### Rust

`ade/tauri/src/main.rs`:

```rust
mod environments;
// w builderze, obok pozostałych .manage(...)
.manage(environments::Environments::default())
```

`ade/tauri/src/commands.rs`, w makrze `all!` (kolejność dowolna):

```rust
environments::environments_view,
environments::environments_refresh,
environments::environment_save,
environments::environment_forget,
environments::environment_default,
environments::environment_describe,
environments::environment_add_route,
environments::environment_set_route,
environments::environment_weight,
environments::environment_balancing,
environments::environment_ssh_hosts,
environments::environment_wsl_distros,
environments::environment_plan,
environments::environment_run,
environments::environment_jobs,
environments::environment_job_events,
environments::environment_job_cancel,
environments::environment_job_answer,
environments::environment_launch,
environments::environment_place,
environments::environment_handoff,
```

`ade/tauri/capabilities/default.json`, w `permissions` (test zgodności listy z `commands.rs` tego wymaga):

```json
"allow-environments-view", "allow-environments-refresh", "allow-environment-save", "allow-environment-forget",
"allow-environment-default", "allow-environment-describe", "allow-environment-add-route", "allow-environment-set-route",
"allow-environment-weight", "allow-environment-balancing", "allow-environment-ssh-hosts", "allow-environment-wsl-distros",
"allow-environment-plan", "allow-environment-run", "allow-environment-jobs", "allow-environment-job-events",
"allow-environment-job-cancel", "allow-environment-job-answer", "allow-environment-launch", "allow-environment-place",
"allow-environment-handoff"
```

Zdarzenie `environment-job` korzysta z istniejącego `core:event:allow-listen`. Moduł używa z kodu wspólnego tylko `crate::ipc::new_id()`, `crate::cli_sessions::default_command()`, `ade_core::agents::attach::{isolated, hosts, host, on_host}`, `ade_core::agents::{attaches, program_on_path}`, `ade_core::store` i `ade_core::log::redact`. Nie wymaga nowych zależności w `Cargo.toml`.

### Typy

`UPDATE_BINDINGS=1 cargo test -p ade-tauri` zapisuje `ade/web/src/environment-bindings.ts` z typów modułu, osobno od `bindings.ts`. Po regeneracji trzeba uruchomić `oxfmt` na tym pliku, bo `.oxfmtrc.json` wyłącza z formatowania tylko `src/bindings.ts`. Test `environment_bindings_match_the_rust_types` porównuje treść bez układu i separatorów, więc przechodzi na pliku sformatowanym. Alternatywa po stronie wspólnej: dopisać `src/environment-bindings.ts` do `ignorePatterns` i przywrócić porównanie dokładne.

### Okno

Najkrótsza droga to jedna trasa w `ade/web/src/router.tsx`:

```tsx
import { EnvironmentsRoute, environmentsSearch } from "./environment-route";

const environmentsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/environments",
  validateSearch: environmentsSearch,
  component: function Environments() {
    return <EnvironmentsRoute search={environmentsRoute.useSearch()} close={() => void router.navigate({ to: "/" })} />;
  },
});
// i environmentsRoute w rootRoute.addChildren([...])
```

Testy end to end otwierają `#/environments`, `#/environments?cwd="…"&pick=true` i polegają na tej trasie. Trzy miejsca docelowe:

| Miejsce | Komponent | Co przekazać |
|---|---|---|
| Sekcja Settings | `<EnvironmentsSettings start={…} />` z `environment-page.tsx` | `start(command, environment)` opcjonalne. Bez niego wiersze nie pokazują „New session”. Komponent sam czyta dane (`ENVIRONMENTS_QUERY`) i potrzebuje tylko `QueryClientProvider`, który już jest w `main.tsx`. |
| Okno `/env` | `<EnvironmentPicker cwd start manage close />` z `environment-picker.tsx` | `cwd` folderu sesji, `start(command, environment)` wywołujące `startSession(command, cwd)` i otwierające sesję, `manage` otwierające stronę środowisk. |
| Menu sesji, „Continue on another machine…” | `<HandoffDialog session move close />` z `environment-handoff.tsx` | `move = (host) => sessionAction(id, "command", moveCommand(host)).then((reply) => reply.text ?? "")`. Pozycję menu warto wyłączyć dla sesji, które nie są sesjami Agent CLI. Dialog i tak pokaże powód z Rusta. |

## IPC

Wszystkie polecenia zwracają `Result<_, String>`, a komunikat błędu mówi, co się stało i że nic nie zostało zmienione.

| Polecenie | Argumenty | Wynik | Sięga poza ten komputer |
|---|---|---|---|
| `environments_view` | brak | `EnvironmentsView` | nie, czyta dwa lokalne pliki i ostatni wynik odświeżenia |
| `environments_refresh` | brak | `EnvironmentsView` | tak: `tailscale status --json`, `agent --version`, `agent connect --hosts`, `agent service status`, `agent connect --sessions --on <host>` dla hostów online |
| `environment_save` | `name` | `EnvironmentsView` | nie |
| `environment_forget` | `id` | `EnvironmentsView` | nie |
| `environment_default` | `name` (`local`, `auto` albo oferowany host) | `EnvironmentsView` | nie |
| `environment_describe` | `id`, `label`, `icon` | `EnvironmentsView` | nie |
| `environment_add_route` | `route` (`{kind:"ssh",target}` lub `{kind:"wsl",distro}`), `label` | `EnvironmentsView` | nie |
| `environment_set_route` | `id`, `route` lub `null` | `EnvironmentsView` | nie |
| `environment_weight` | `id`, `weight` (100, 50, 25, 0) | `EnvironmentsView` | nie |
| `environment_balancing` | `enabled` | `EnvironmentsView` | nie |
| `environment_ssh_hosts` | brak | `SshHost[]` | nie, czyta `~/.ssh/config` |
| `environment_wsl_distros` | brak | `Distro[]` | nie, `wsl.exe` lokalnie |
| `environment_plan` | `action` (`check`, `service_install`, `service_restart`, `service_uninstall` z `id`) | `Plan` z biletem | nie |
| `environment_run` | `ticket` | identyfikator zadania | tak, zgodnie z planem |
| `environment_jobs` | brak | `JobSummary[]` | nie |
| `environment_job_events` | `job`, `after` | `JobEvent[]` | nie |
| `environment_job_cancel` | `job` | brak | kończy proces zadania |
| `environment_job_answer` | `job`, `prompt`, `answer` lub `null` | brak | odpowiedź trafia do `ssh` |
| `environment_launch` | `id` | `string[]`, polecenie dla `start_session` | nie |
| `environment_place` | `cwd` | `Placement` | tak przy równoważeniu: pyta hosty online o sesje |
| `environment_handoff` | `session` | `HandoffView` | nie |

Zdarzenie `environment-job` niesie `JobEvent { job, seq, update }`, gdzie `update` to `line`, `prompt`, `prompt_closed` albo `end`. Okno po przeładowaniu odtwarza zadanie przez `environment_job_events` i scala je z bieżącymi zdarzeniami po `seq`.

## Droga uruchamiania sesji

1. Okno pyta `environment_launch(id)` albo, dla wyboru automatycznego, `environment_place(cwd)`. Polecenie buduje Rust: `["agent","serve"]` dla tego komputera, `["agent","serve","--on",<host>]` dla hosta. Host musi być na liście, inaczej polecenie nie powstaje.
2. Okno wywołuje istniejące `start_session(command, cwd)`. Dalej działa niezmieniony kod: `attach` uruchamia `agent connect --on <host>`, a CLI sprawdza właściciela hosta w Tailscale przed wysłaniem czegokolwiek.
3. Przeniesienie działającej sesji to `/move <host>` wysłane przez `session_action(id, "command", …)`. `environment_handoff` mówi wcześniej, czy sesja może się przenieść (sesja Agent CLI, z zapisaną rozmową, bez trwającej tury) i dokąd (bez hosta, na którym już jest, z powodem dla hostów offline lub bez listenera).

Równoważenie (`environment_place`) działa na tym urządzeniu: wynik `(zajęte + 1) / waga` wśród komputerów, które używały danego folderu, przy remisie wygrywa ten komputer, `Manual only` nigdy nie jest wybierany, a host często offline (poniżej 22 h na dobę w większości dni po co najmniej dwóch dniach obserwacji) tylko wtedy, gdy nie ma innego.

## Potwierdzenia, odwołanie dostępu, prywatność

**Potwierdzenia.** Żadne pojedyncze wywołanie z okna nie włącza ani nie wyłącza listenera. `environment_plan` zwraca tytuł i skutki sformułowane w Ruście oraz bilet. `environment_run` przyjmuje tylko bilet, jeden raz, w ciągu pięciu minut, najwyżej 16 otwartych. Sprawdzenie hosta nie wymaga potwierdzenia, bo niczego nie zmienia, ale też idzie przez bilet. Akcja jest przyjmowana tylko dla hosta z listy (ten komputer, `environments`, rekord urządzenia albo host zgłoszony przez Tailscale).

**SSH.** Wymuszone opcje: `StrictHostKeyChecking=ask`, `ClearAllForwardings=yes`, `ForwardAgent=no`, `ForwardX11=no`, `PermitLocalCommand=no`, `RequestTTY=no`, `ConnectTimeout=10`, `ServerAliveInterval=5`, `ServerAliveCountMax=3`, `NumberOfPasswordPrompts=2`. Cel jest walidowany i podawany po `--`. Skrypt trafia na standardowe wejście `sh` po drugiej stronie, więc powłoka logowania hosta (np. fish) go nie parsuje. Nieznany klucz hosta jest pytaniem w oknie z odciskiem i przyciskami „Trust this host” i „Decline”. Zmieniony klucz kończy akcję przed jakimkolwiek pytaniem. Hasło, hasło klucza i kod 2FA wpisuje się w ukryte pole. Odpowiedź idzie raz przez FIFO w katalogu 0700 i nie jest argumentem, zmienną środowiskową, plikiem ani wpisem w zdarzeniach. Na Windows nie ma okna odpowiedzi, więc `ssh` działa z `BatchMode=yes` i wymaga agenta kluczy.

**Odwołanie dostępu.** Na tym komputerze „Stop accepting…” uruchamia `agent service uninstall`, ustawia `serve_tailnet` na `false` (listener uruchomiony ręcznie też odmówi) i sprawdza, że na porcie nic nie odpowiada. Jeśli odpowiada, akcja kończy się błędem z instrukcją. Na innym komputerze „Stop listener…” robi `agent service uninstall` po drodze administracyjnej, a plan mówi wprost, że `serve_tailnet` tam zostaje włączone. Odebranie dostępu pojedynczemu urządzeniu oznacza usunięcie go z tailnetu, bo ADR 0002 ma jeden poziom zaufania. Sekcja „Sharing & access” pokazuje, które urządzenia listener wpuści, a które odrzuci i dlaczego. „Forget” usuwa host tylko z listy tego urządzenia i mówi, że na hoście nic się nie zmienia.

**Prywatność.** Otwarcie danych strony (`environments_view`) nie uruchamia żadnego programu. Otwarcie widoku jest prośbą o sprawdzenie i odświeża raz, potem tylko na „Refresh”. Wyjście zadań przechodzi przez `ade_core::log::redact`. Nazwy, ikony, wagi i obserwacje obecności zostają w magazynie tego urządzenia.

## Odwzorowanie T3-148 do T3-154

| ID | Co jest | Czego nie ma i dlaczego |
|---|---|---|
| T3-148 | Lista środowisk, stan tego komputera, nazwa i ikona, zapisane i wykryte hosty, kto ma dostęp, endpoint Tailscale jako adresy listenera. | Kody parowania, zakresy klientów, dostęp z LAN, Tailscale HTTPS i lista autoryzowanych klientów z odwołaniem pojedynczego. ADR 0002 nie ma tokenów ani zakresów. Tożsamość potwierdza Tailscale przy każdym połączeniu. |
| T3-149 | Hosty z `~/.ssh/config`, dodanie `user@host` lub aliasu, instalacja agenta i listenera, dialog klucza hosta, hasła i 2FA, restart i zatrzymanie. | Przekierowanie portów i sesje przez SSH, świadomie. Sesja wymaga Tailscale na hoście. Transport samym SSH wymagałby zmiany CLI (`agent connect` jako przekaźnik stdio), poza moim obszarem. `ControlMaster` nie jest używany. |
| T3-150 | Lista dystrybucji WSL, dodanie dystrybucji jako hosta, sprawdzenie i instalacja przez `wsl.exe --exec sh`. | Tryb „WSL only” i drugi serwer w WSL. ADE nie ma własnego serwera do przeniesienia. **Nie testowane**: nie miałem maszyny z Windows. |
| T3-151 | Brak odpowiednika. | Linki między środowiskami, mapa, prośby o dostęp. Każdy komputer tego samego loginu jest od razu osiągalny, więc nie ma czego łączyć ani zatwierdzać. |
| T3-152 | Dialog przeniesienia z powodami blokady z Rusta, potwierdzenie skutków, `/move <host>` przez CLI. | Propozycja przeniesienia od agenta i klonowanie projektu z dialogu. Kopiowanie robi CLI (rsync). |
| T3-153 | Przełącznik i wagi `Prefer`, `Normal`, `Less often`, `Manual only`, rozpoznanie hostów często offline, `default_environment: auto`. | Udostępnianie PR między środowiskami. ADE nie ma takiej funkcji po stronie serwera. |
| T3-154 | Instalacja, stan, restart i odinstalowanie przez `agent service`, lokalnie i na hoście, ze ścieżką logu. | `service.env` i ochrona OOM. CLI ich nie ma. Na Windows `agent service` nie istnieje i strona mówi, co zrobić zamiast tego. |

## Harness i miejsca symulacji

Testy integracyjne nie dotykają tailnetu, konfiguracji SSH, launchd ani hostów użytkownika. Wszystko powstaje w katalogach domowych testu (`/tmp/ade-t3-e2e-*`) i znika po teście. Na Studio działa prawdziwy listener użytkownika (`gui/501/com.rokartur.agent.tailnet`, pid 702). Test porównuje jego stan przed i po każdym scenariuszu i pid pozostał ten sam.

| Element | Prawdziwy czy symulowany |
|---|---|
| Aplikacja | Prawdziwa, zbudowana paczka `Agent.app` sterowana przez CDP. |
| Agent CLI | Prawdziwy (`cli/target/debug/agent`), za skryptem, który ustawia `PATH` tak, by zaczynał się w katalogu testu. `agent service`, `agent serve --tailnet`, `agent connect --hosts` i `--sessions` to prawdziwy kod. |
| `ssh` | Prawdziwy klient systemowy z opcjami, które nadaje aplikacja. |
| `sshd` | Prawdziwy `/usr/sbin/sshd`, uruchomiony przez test bez uprawnień roota na `127.0.0.1` i losowym porcie, z własnym kluczem hosta, jednym kluczem w `authorized_keys`, wyłączonym przekierowaniem i `ForceCommand`, który ustawia `HOME`, `SHELL=/bin/sh` i `PATH` na drugi katalog domowy testu. |
| `tailscale` | **Symulowany**: skrypt drukuje plik statusu testu dla `status` i właściciela dla `whois`. Każde inne polecenie kończy się błędem i jest zapisywane, więc `up`, `serve` lub `funnel` byłoby widać. |
| `launchctl` | **Symulowany**: skrypt trzyma załadowane zadania w katalogu testu i sam uruchamia program z plist, czyli prawdziwe `agent serve --tailnet`. `KeepAlive` nie jest odtwarzany. |
| Drugi komputer | **Symulowany** jako drugi katalog domowy na tej samej maszynie. Listener odrzuca połączenie z własnego adresu, więc przekaźnik testu, tylko na loopbacku, nadaje połączeniu inny lokalny adres źródłowy. Nic nie nasłuchuje poza `127.0.0.1` i `::1`. |
| Dostawca modelu | Nieużywany. Test nie wysyła wiadomości do sesji. |

Dwie rzeczy wyszły dopiero na tym harnessie i są poprawione:

- OpenSSH nie oznacza pytania o klucz hosta (`SSH_ASKPASS_PROMPT` jest puste), więc okno pokazywało je jako pole hasła. Teraz pytanie rozpoznawane jest po treści z `sshconnect.c` i pokazywane jako potwierdzenie z odciskiem. Jest na to test jednostkowy z rzeczywistym tekstem.
- Powłoka logowania na macOS (`path_helper`) ustawia `/bin` przed resztą `PATH`, więc `launchctl` z testu przegrałby z prawdziwym. Harness dopisuje katalog testu w `.profile` drugiego katalogu domowego i w skrypcie `agent`, a test kontroluje, że prawdziwy listener nie został ruszony.

Poza tym plan akcji przyjmował dowolną poprawną nazwę jako cel `ssh`. Teraz przyjmuje tylko hosty z listy.

## Dowody

Wszystko uruchomione 20 grudnia 2026 r. na Mac Studio w kopii `/tmp/ade-t3-6517-env-S7fUck` (osobne `target-ade`, `target-cli`, `HOME`), macOS 27.3 arm64, rustc 1.100.1, `CARGO_BUILD_JOBS=2`, Bun 1.5.0, Playwright 1.66.0, OpenSSH 10.6p1. Logi są w `/tmp/ade-t3-6517-env-S7fUck/logs`.

| Etap | Polecenie | Wynik |
|---|---|---|
| Przed zmianami | `cargo test -p ade-tauri --locked` (bez moich plików) | 43/43 (`before-tauri-test.log`) |
| Pierwsza kompilacja | `cargo check -p ade-tauri --all-targets --locked` | bez błędów, jedno ostrzeżenie o nieużywanym imporcie, usunięte |
| Po zmianach | `cargo test -p ade-tauri --locked` | **76/76**, w tym 33 testy modułu (`final-test.log`) |
| Po zmianach | `cargo clippy -p ade-tauri --all-targets --locked -- -D warnings` | 0. Pierwsze uruchomienie zgłosiło `chunks_exact` w `wsl.rs`, poprawione |
| Po zmianach | `cargo fmt -p ade-tauri --check` | moje pliki czyste. Zostają różnice w `ipc.rs` i `main.rs`, obecne przed zmianami |
| Po zmianach | `bun run test` | 459/459 w 41 plikach, w tym 14 testów `environment-model.test.ts` |
| Po zmianach | `bun run typecheck` | 1 błąd, w `src/tab-content.tsx(156,36)`, poza moją grupą. W moich plikach 0 |
| Po zmianach | `bun run lint` | 0 błędów, 2 ostrzeżenia w `project-sources-model.ts` |
| Po zmianach | `oxfmt --check` na moich plikach | czysto. `bun run fmt` dla całości zgłasza 34 pliki spoza mojej grupy |
| Paczka | `bun run tauri build --bundles app -- --locked` | `Agent.app`, SHA-256 `ade-tauri`: `6825d21f46f0ab4ef7d0d846d4cf1caee54e65ca9b67793cb0c5fa47e8f57404` |
| End to end | `ADE_APP=… ADE_AGENT_CLI=… bun run e2e environments` | **3/3 trzy razy z rzędu** (40,1 s, 42,8 s, 35,6 s) |
| End to end, całość | `bun run e2e` (138 testów, 17,7 min, `e2e-full.log`) | 121 zielonych, w tym 3/3 środowisk. **17 czerwonych** w `question` (2), `serve` (1), `serve-panels` (5), `thread` (3), `usage` (4), `window` (2). Przyczyny nie ustaliłem, patrz ograniczenia |

Przebieg testów end to end przed dojściem do zielonego:

| Uruchomienie | Wynik | Przyczyna |
|---|---|---|
| 1 | nie wystartowało | `scripts/test-studio.sh` nie dostał odpowiedzi od BetterDisplay przez `ssh`. Dalsze uruchomienia idą bezpośrednio przez `bun run e2e`, bez wirtualnego ekranu i bez kontroli pozycji okna. |
| 2 | 2/3 | Test zakładał, że niezapisany host offline jest na liście. CLI oferuje tylko zapisane i te online. Błąd testu. |
| 3 | 0/1 | Dialog miał tytuł `Check ssh:box` zamiast `Check box`. Poprawka w Ruście. Na zrzucie widać, że pytanie o klucz hosta doszło do okna jako potwierdzenie. |
| 4 | 0/1 | Picker nie otwierał się po zmianie parametrów już zamontowanej trasy. Poprawka w `environment-route.tsx`. |
| 5, 6 | 1/1, potem 3/3 ×3 | |

Co sprawdzają trzy scenariusze:

| Scenariusz | Sprawdzone |
|---|---|
| Lista to dwa lokalne pliki | Pierwszy odczyt bez sondowania. Odrzucenie nazw i celów `ssh` wyglądających jak opcje (`-oProxyCommand=id`, `box; id`). Zapis `environments` i `default_environment` z zachowaniem nieznanego klucza i trybem 0600. Zapomnienie hosta domyślnego przywraca ten komputer. Wagi i przełącznik w magazynie urządzenia, nie w ustawieniach CLI. Polecenie startu tylko dla hosta z listy. Bilet nieznany i host spoza listy odrzucone. |
| Ten komputer | Przed odświeżeniem żaden program nie został uruchomiony (puste dzienniki `tailscale` i `agent`). „Cancel” niczego nie zmienia. Plan podaje port, login i liczbę wpuszczanych urządzeń. Po potwierdzeniu działa prawdziwy listener na adresie Tailscale, `serve_tailnet` jest `true`, nieznany klucz ustawień zachowany. Restart daje nowy proces. „Stop accepting” kończy proces, usuwa plist, ustawia `serve_tailnet` na `false`, port nie odpowiada, a `agent serve --tailnet` uruchomiony ręcznie odmawia. `tailscale` wywołano tylko ze `status`. |
| Inny komputer przez SSH | Dialog podaje hosty z `~/.ssh/config` bez wzorców. Odmowa klucza kończy akcję, na hoście nic nie uruchomiono, `known_hosts` nie powstał, mimo `StrictHostKeyChecking no` w konfiguracji. Zaufanie i hasło klucza w ukrytym polu dają wynik sprawdzenia, a host trafia pod swoją nazwę z tailnetu. Instalacja uruchamia listener w katalogu domowym hosta i nie zmienia ustawień tego komputera. Po odświeżeniu host jest „Ready” przez tailnet, a jego listener pytał `whois` o adres źródłowy. Picker startuje sesję poleceniem z Rusta. Przeniesienie jest zablokowane z powodem, cel offline oznaczony. Zatrzymanie listenera na hoście. Zmieniony klucz hosta kończy akcję bez pytania i bez uruchomienia czegokolwiek. Hasło nie występuje w żadnym zdarzeniu ani pliku obu katalogów domowych. Żadne wyjście nie wspomina o przekierowaniu, choć konfiguracja ma `LocalForward` na zajęty port (kontrola ręczna: bez `ClearAllForwardings=yes` `ssh` wypisuje `cannot listen to port`). |

## Ograniczenia i rzeczy otwarte

- **Windows i WSL nie były uruchamiane.** Kod dla `wsl.exe` i gałąź `BatchMode=yes` mają tylko testy jednostkowe parsowania i walidacji.
- **Linux**: harness symuluje `launchctl`, więc scenariusze z listenerem są pomijane poza macOS (`test.skip` z powodem). Pierwszy scenariusz działa wszędzie. Ścieżka `systemctl --user` jest kodem CLI i nie była tu ćwiczona.
- **Start agenta na hoście i `/move`** nie były wykonane do końca: test tworzy sesję z poleceniem `agent serve --on localhost` i sprawdza widok przeniesienia, ale nie wysyła wiadomości, bo wymagałoby to dostawcy modelu. Sam transport (`agent connect --sessions --on`) jest sprawdzony na prawdziwym listenerze.
- **Hasło konta i 2FA przez SSH** nie były ćwiczone, bo `sshd` bez roota nie uwierzytelnia hasłem. Tę samą drogę (ukryte pole, FIFO) przechodzi hasło klucza.
- **Pełna paczka e2e ma 17 czerwonych testów poza środowiskami i nie wiem, czy któryś wynika z tej pracy.** Paczki sprzed zmian nie uruchomiłem, więc nie ma porównania, a powtórki nie zrobiłem, bo orkiestrator wstrzymał kolejne uruchomienia na Studio. Za tym, że to nie moje zmiany, przemawia tylko poszlaka: w kopii poza własnymi plikami dodałem rejestrację modułu i jedną trasę, żaden z 17 komunikatów nie dotyczy środowisk (liczby wierszy w Usage, brak pola liczbowego w odpowiedzi sesji, zamknięta strona, limity 60 s), kopia jest migawką lustra z trwających prac (stąd błąd `tsc` w `tab-content.tsx`), CLI w kopii to 0.1.142, a Studio było w tym czasie obciążone. To wymaga powtórzenia na lustrze.
- Przed zmianami zmierzony jest tylko `cargo test`. Błędy `tsc`, `oxfmt` i `cargo fmt` wymienione wyżej leżą w plikach spoza mojej grupy.
- `serde_json` bez `preserve_order` zapisuje klucze `settings.json` alfabetycznie. Treść i nieznane klucze zostają, kolejność nie.
- Skrypt askpass jest plikiem wykonywalnym w katalogu tymczasowym. Na systemie z `noexec` dla tego katalogu `ssh` nie zada pytań i akcja skończy się błędem uwierzytelnienia.
- `KeepAlive` launchd, zachowanie po restarcie systemu i prawdziwy tailnet z wieloma użytkownikami nie są objęte testem. Regułę wpuszczania sprawdzają testy jednostkowe CLI i widok „Sharing & access” na danych symulowanych.
- „Forget” nie pyta o potwierdzenie, bo zmienia tylko listę tego urządzenia.
