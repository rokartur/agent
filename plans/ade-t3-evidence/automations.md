# Automatyzacje w oknie Agenta: zadania cykliczne, webhooki, Workflows (T3-103..106)

- **Wzorzec:** T3 Code `0.1.18-nightly.20261220.6517`, commit `3f4e5a218213c8885d9fe10f2c4478829385e5fc` (czytany tylko do odczytu; nic nie skopiowano, ani kodu, ani SVG).
- **Zakres:** T3-104 (zadania cykliczne), T3-105 (webhooki bez gałęzi T3 Connect), T3-106 (Workflows), T3-103 w części, która dotyczy okna (sekcja 6).
- **Stan i wyniki:** sekcja 8 (w tym lista tego, co nie zostało zweryfikowane). Wszystkie polecenia sprawdzające biegły wyłącznie przez `ssh studio` w kopii `/tmp/ade-t3-6517.S7fUck/automation-lab`.

## 1. Pliki (wszystkie nowe, wszystkie moje)

| Plik | Co zawiera |
| --- | --- |
| `ade/tauri/src/automations.rs` | korzeń modułu: stan `Automations`, `start`, zegar, nasłuch, 18 komend IPC, test generujący `automations-bindings.ts` |
| `ade/tauri/src/automations/model.rs` | typy zapisu i widoku (`serde` + `specta::Type`) |
| `ade/tauri/src/automations/engine.rs` (+ `engine_tests.rs`) | silnik: zadania, przebiegi, webhooki, pytania; zegar jest argumentem; kontrakt `Host` / `SessionEvent` |
| `ade/tauri/src/automations/session_host.rs` | adapter `Host` na istniejący stan sesji (`Store`, `ipc::*`, `Sessions`) |
| `ade/tauri/src/automations/schedule.rs` | kiedy zadanie jest należne (interwał, godzina + dni, cron, raz) |
| `ade/tauri/src/automations/webhook.rs` | placeholdery, ramka danych z zewnątrz, redakcja, filtry, weryfikacja podpisu |
| `ade/tauri/src/automations/listener.rs` | nasłuch HTTP/1.1 tylko na `127.0.0.1` |
| `ade/tauri/src/automations/store.rs` | pliki pod `<root>/automations/` (zapis atomowy, 0600/0700) |
| `ade/tauri/src/automations/workflows.rs` | zapisane skrypty Workflow: lista, odczyt, zapis z hashem, usuwanie, prompt startowy |
| `ade/tauri/src/automations/crypto.rs` | SHA-256, HMAC-SHA256, porównanie w stałym czasie i losowe tokeny, wszystko z `ring` |
| `ade/web/src/automations-bindings.ts` | generowany z typów Rusta (jak `environment-bindings.ts`) |
| `ade/web/src/automations-ipc.ts` | wywołania komend, typy z bindings, `onAutomations` |
| `ade/web/src/automations-model.ts` (+ `.test.ts`) | formularz ↔ draft, walidacja, opisy, wybór klawiszami |
| `ade/web/src/automations-tasks.tsx` | Ustawienia → Scheduled tasks, adres webhooka, Deliveries |
| `ade/web/src/automations-workflows.tsx` | strona Workflows i sekcja Labs |
| `ade/web/src/automations-views.test.tsx` | widoki renderowane do tekstu |
| `ade/web/src/automations.css` | geometria (klasy `automations-*`, tokeny design systemu) |
| `ade/web/e2e/automations.e2e.ts` | trzy scenariusze na zbudowanej aplikacji i własnym `HOME` |

Nie zmieniłem żadnego pliku, którego nie utworzyłem: manifestów, CLI, plików wspólnych, `bindings.ts`, mirrorów.

## 2. Haki integracji (pliki wspólne, robi agent główny)

### 2.1 Zależności

**Żadnych nowych.** Rust: `ade-core`, `serde`, `serde_json`, `specta`, `tauri`, `base64`, `ring` (wszystkie już w `ade/tauri/Cargo.toml`), w testach `specta-util`, `specta-typescript`, `specta-serde` (już w dev-dependencies). SHA-256, HMAC, weryfikacja podpisu i losowość idą przez `ring::{digest, hmac, rand}`; w module nie ma ręcznie pisanej kryptografii. Web: `@rokartur/ui`, `@tanstack/react-query`, `@tauri-apps/api`.

### 2.2 Rust

```rust
// main.rs
mod automations;
// builder
.manage(automations::Automations::open(&root))      // root = katalog danych aplikacji (~/.agents/app)
// setup, po zarejestrowaniu Store i ipc::Sessions
if bench.is_none() { automations::start(&handle)?; } // Result<(), String>; drugie wywołanie zwraca błąd
```

`Automations::open` tylko czyta pliki. Zegar i (jeśli użytkownik go włączył) nasłuch startują dopiero w `start`. `start` sam tworzy adapter `SessionHost` na `State<Mutex<Store>>` i `State<ipc::Sessions>`, więc oba muszą być zarządzane wcześniej.

Komendy do `commands::all!` (wszystkie `automations::…`) i `allow-…` w `capabilities/default.json` (myślniki zamiast podkreśleń):

```
automations_view            automation_task_save      automation_task_enable   automation_task_delete
automation_task_run         automation_runs           automation_webhook_address automation_webhook_rotate
automation_deliveries       automation_settings       workflow_definitions     workflow_definition
workflow_definition_save    workflow_definition_delete workflow_start          workflow_run_answer
workflow_run_resume         workflow_run_cancel
```

Typy dla weba: `UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked automation_bindings` zapisuje `ade/web/src/automations-bindings.ts` (osobny plik, bo `View`, `Choice`, `Settings` kolidowałyby w `bindings.ts`); potem `oxfmt` na tym pliku. Test porównuje bez białych znaków, jak w `environments.rs`. `.oxfmtrc.json` nie wymaga zmiany.

Używam z plików wspólnych (tylko wołam, sygnatury jak dziś): `ipc::start_session`, `ipc::send_prompt`, `ipc::session_action` + `ipc::SessionAction`, `ipc::cancel_turn`, `ipc::answer`, `ipc::command_of`, `ipc::Sessions::{records, forget}`, `ade_core::store::{Store, SessionMeta, Section, now_ms}`, `ade_core::event::{Event, Record}`, `ade_core::agents::attaches`, `ade_core::wake::{Cron, local}`, `ade_core::log::redact`. Zmiana którejkolwiek sygnatury łamie tylko `session_host.rs`.

### 2.3 Web

```tsx
// settings-page.tsx: tytuły "Scheduled tasks" i "Labs" (oba tylko dla urządzenia, nie dla projektu)
import { ScheduledTasksSettings } from "./automations-tasks";
import { WorkflowLabs } from "./automations-workflows";
{page === "Scheduled tasks" && (
  <ScheduledTasksSettings
    project={project}                       // folder projektu czatu; nowe zadanie startuje tam sesje
    agent={agent}                           // komenda agenta czatu; [] = domyślny
    session={chat && { id: chat.id, title: chat.title }}   // opcjonalnie: do trybów „jedna sesja”
    openSession={openSession}
    close={close}                           // opcjonalnie: „Open session” zamyka wtedy ustawienia (leżą nad czatem)
  />
)}
{page === "Labs" && <WorkflowLabs openWorkflows={() => setPage("workflows")} />}

// workspace.tsx: page === "workflows"
import { WorkflowsPage } from "./automations-workflows";
<WorkflowsPage project={projectOf(chat) || undefined} agent={chat?.command ?? []}
  close={() => setPage(null)} openSession={setCurrent} />   // strona sama woła close() po openSession()
```

Do zrobienia centralnie, jeśli chcesz: komenda palety „Open workflows” (`setPage("workflows")`). CSS importują same komponenty. Ikon nie używam (lista `icons.ts` jest wspólna), przyciski mają tekst.

Skrypt, którym okablowałem własną kopię labu (dokładnie powyższe zmiany, idempotentny): `/tmp/ade-t3-6517.S7fUck/automation-lab-wire.py` na Studio.

## 3. Kontrakt ze stanem sesji

Serwer sesji zostaje źródłem prawdy. Silnik nie uruchamia agentów, nie pisze do magazynu sesji i nie zna protokołu: prosi `Host` i słucha `SessionEvent` (`automations/engine.rs`).

```rust
pub trait Host: Send + Sync {
    fn session(&self, id: &str) -> SessionState;              // Missing | Archived | Idle | Busy { serve }
    fn launch(&self, launch: &Launch) -> Result<Launched, String>; // zwraca od razu; koniec tury przychodzi zdarzeniem
    fn stop(&self, session: &str) -> Result<(), String>;
    fn settle(&self, session: &str) -> Result<(), String>;    // cichy przebieg → Settled, chyba że przypięta/uśpiona/pracuje
    fn answer(&self, session: &str, question: &Question, choice: Option<&str>, reason: Option<&str>) -> Result<(), String>;
}
pub struct Launch { run: String, target: Target, prompt: String }
pub enum Target {
    New { project: String, command: Vec<String>, title: String },
    Session { id: String, fresh: bool, via: Via },            // Via: Start | Steer | Queue
}
pub enum SessionEvent {
    TurnStarted { run }, TurnEnded { run, replied, error }, Asked { run, question },
    Answered { run, question }, Deleted { session },
}
```

Adapter `SessionHost` (`session_host.rs`) mapuje to na to, co już jest:

| Kontrakt | Istniejący stan |
| --- | --- |
| `session` | `Store::session` + `Store::running`; `serve` = `agents::attaches(command_of(meta))` |
| `launch` → `New` | `ipc::start_session(command, project)` + tytuł w `SessionMeta`; potem `ipc::send_prompt` |
| `launch` → `Session { fresh }` | `Sessions::forget` + wyczyszczone `agent_session`/`handoff` (nowy kontekst w tej samej sesji) |
| `Via::Start` | `ipc::send_prompt`; odmowa (`Err`) wraca jako `TurnEnded { error }` |
| `Via::Steer` / `Via::Queue` | `ipc::session_action(Steer \| Queue)`, czyli kolejka i steer samego serwera sesji; tylko gdy `serve` |
| `stop` | `ipc::cancel_turn` |
| `settle` | `SessionMeta { section: Settled, unread: false }`, tylko dla `Active`, niearchiwalnej, bez `wake`, nie w toku |
| `answer` | `ipc::answer` z `{"action":"accept","content":{pole: wybór[, pole_typed: powód]}}` albo `{"action":"decline"}` |
| zdarzenia | wątek na przebieg czyta `Sessions::records` co 750 ms od zapamiętanej długości: `TurnStart` → `TurnStarted`, `Question` → `Asked`, `Answered` → `Answered`, `TurnEnd` → `TurnEnded` (`replied` = była niepusta odpowiedź agenta, `error` z `Event::Error` albo `stop_reason` `error`/`cancelled`, po `log::redact`) |

Świadomie nie dodałem haka w `ipc.rs` (plik wspólny): adapter odpytuje rekordy. Jeśli wolisz push, wystarczy wołać `app.state::<Automations>().report(&app, event)` z miejsca, gdzie tura się kończy, i usunąć `watch`; silnik się nie zmienia.

Gwarancje silnika wobec hosta: wywołania hosta nigdy pod blokadą stanu; jeden `tick` naraz; `launch` z tym samym `run` nie jest ponawiany po sukcesie; przebieg oznaczony jako uruchomiony jest zapisany **przed** wywołaniem `launch` (po awarii nie startuje drugi raz, tylko jest uzgadniany z sesją przy starcie).

Uprawnienia: przebieg to zwykła sesja użytkownika startowana tymi samymi komendami co z okna. Moduł nie ustawia trybu uprawnień, nie przekazuje flag i nie omija polityki; obowiązują ustawienia, tryb i `max_mode` sesji. Sesja związana z zadaniem, która jest zarchiwizowana, nie jest budzona (przebieg kończy się błędem), usunięta usuwa zadanie.

## 4. Komendy IPC

Wszystkie `async`, praca w `spawn_blocking`. Po każdej zmianie Rust emituje zdarzenie `"automations"` (payload: numer rewizji), strony odświeżają zapytania TanStack Query.

| Komenda | Argumenty | Wynik |
| --- | --- | --- |
| `automations_view` | | `View { tasks: TaskView[], settings, listener, utc_offset_minutes, revision }` |
| `automation_task_save` | `draft: TaskDraft` (z `id` = edycja; `secret` tylko gdy wpisany) | `View` |
| `automation_task_enable` | `task`, `enabled` | `View` |
| `automation_task_delete` | `task` | `View` |
| `automation_task_run` | `task` | `Run` |
| `automation_runs` | `task: string \| null`, `workflows: bool` | `Run[]`, najnowsze pierwsze |
| `automation_webhook_address` | `task` | `WebhookAddress { path, url \| null, has_secret }` |
| `automation_webhook_rotate` | `task` | `WebhookAddress` (stary adres przestaje działać od razu) |
| `automation_deliveries` | `task` | `Delivery[]` (ostatnie 50, po redakcji) |
| `automation_settings` | `patch: { webhooks?, workflows?, skipped_runs_kept? }` | `View` |
| `workflow_definitions` | | `Definition[]` |
| `workflow_definition` | `file` | `DefinitionText { definition, text }` |
| `workflow_definition_save` | `file`, `text`, `expected: hash \| null` | `Definition` |
| `workflow_definition_delete` | `file` | |
| `workflow_start` | `file`, `input`, `key \| null`, `project`, `command` | `Run` (ten sam `key` zwraca istniejący przebieg) |
| `workflow_run_answer` | `run`, `choice \| null`, `reason \| null` | |
| `workflow_run_resume` | `run` | |
| `workflow_run_cancel` | `run`, `reason \| null` | |

Sekret podpisu i token adresu nigdy nie są w `View`, w `tasks.json` ani w logach. Adres zwraca tylko `automation_webhook_address`, na wyraźne żądanie użytkownika (przycisk „Address”).

## 5. Dane na dysku

Wyłącznie `<root>/automations/` (katalog 0700, pliki 0600, zapis przez plik tymczasowy i `rename`):

`tasks.json`, `runs.json`, `settings.json` (`webhooks: false`, `workflows: false`, `port`, `skipped_runs_kept: 500`), `secrets.json` (token adresu i sekret podpisu każdego zadania), `state.json` (klucze powtórek z 7 dni, żądania wstrzymane do scalenia), `deliveries/<task>.json` (50 ostatnich), `workflows/*.js`.

Plik, który się nie czyta, blokuje zapis (nic nie jest nadpisywane) i zatrzymuje przebiegi; strona pokazuje błąd. Nie dotykam ustawień aplikacji, sesji, poświadczeń ani `~/.agents/workflows` CLI.

## 6. Mapowanie na T3-103..106 i świadome różnice

**T3-103.** Reguły delegowania (`SessionMeta.max_mode`, `parent`) są już w `ade-core`; ten moduł ich nie duplikuje i ich nie luzuje: przebieg jest zwykłą sesją i podlega im jak każda. Zadania i cele w tle CLI (`CronCreate`, `ScheduleWakeup`, `/goal`) żyją w sesji i giną z nią; zadania tutaj są trwałe, należą do okna i startują sesje. Nic nie tworzy zadań w harmonogramie systemu (launchd, cron): zadania biegną tylko, gdy Agent jest otwarty, a czas, który minął przy zamkniętym oknie, jest nadrabiany raz (albo pomijany, patrz niżej).

**T3-104, zadania cykliczne.** Wyzwalacze: co N (min. 60 s), godzina `HH:MM` + dni tygodnia, cron (czytnik `ade_core::wake::Cron`, czas lokalny), raz, webhook. Tryby sesji: nowa przy każdym przebiegu / kontynuuj jedną / jedna sesja ze świeżym kontekstem. Gdy sesja pracuje: czekaj (kolejka serwera sesji, a dla sesji bez serwera przebieg czeka w silniku) albo steruj trwającą turą. Pauza, wznowienie (liczy od teraz), „Run now”, limit równoległości, ponowienia po 5/20/80 min, cichy przebieg odkłada sesję do Settled. Workflow jako cel zadania; dzienny przebieg workflow spóźniony o ponad 10 min jest zapisywany jako pominięty (trzymane 500, maks. 10 000).

**T3-105, webhooki.** `POST /hooks/<token>` (token 256 bitów, tylko on jest poświadczeniem; nieznany token → 404 bez różnicy w treści). Podpis HMAC-SHA256 nad surowym ciałem (nagłówek, hex/base64, prefiks), filtry (`equals`, `not_equals`, `starts_with`, `is_one_of`, `exists`, maks. 16), klucz powtórek (7 dni), scalanie po kluczu z oknem ciszy 10–3600 s (domyślnie 120), 60 żądań/min na zadanie → 429 z `Retry-After`, ciało > 1 MiB → 413, „Replace the address”, lista Deliveries. Wartości z żądania trafiają do promptu w ramce `<webhook-data-<id>>` z losowym id, z neutralizacją znaków sterujących promptem; nagłówki i parametry wyglądające na poświadczenia są redagowane przed zapisem i przed promptem.

Różnice wobec T3, wszystkie na rzecz ADR 0002 i zakazu udostępniania w sieci:
- nasłuch jest **wyłączony domyślnie** i wiąże się tylko z `127.0.0.1`; żądanie z nagłówkiem `Origin` (strona WWW) dostaje 403; nie ma przekaźnika T3 Connect, `maxDeliveryAge` ani żadnego gniazda poza loopbackiem. Dostęp z innej maszyny to własny tunel użytkownika;
- zajęty port jest błędem pokazanym na stronie, a nie cichą zmianą portu (adresy, które użytkownik już rozdał, zostają ważne).

**T3-106, Workflows.** Definicje to skrypty narzędzia `Workflow` z CLI (`export const meta = { name, description, phases }`), trzymane w `<root>/automations/workflows/`. Okno nie ma silnika JS, więc przebieg to nowa sesja poproszona o wywołanie `Workflow` ze `scriptPath`; fazy i agenci są widoczni w tej sesji. Strona: Needs you / All runs / Definitions, J/K i strzałki, cyfra wybiera odpowiedź, Enter wysyła albo otwiera sesję, wznowienie i anulowanie, klucz deduplikujący start. Labs: przełącznik (wyłączony domyślnie; wyłączenie wstrzymuje przebiegi, nie gubi ich) i „Skipped runs kept”.

Ograniczenia, o których trzeba wiedzieć:
- `meta` skryptu jest czytane tekstowo (bez wykonywania JS); skrypt z nieczytelnym `meta` jest pokazany z powodem i nie da się go uruchomić ze strony;
- pytanie z jednym polem wyboru (plus opcjonalne pole tekstowe `_typed`/`_other`) da się odebrać na stronie Workflows; każdy inny formularz odsyła do sesji;
- skrypt bramki („gate script”) z T3 pominięty: uruchamiałby kod użytkownika poza sesją i jej uprawnieniami;
- „Steer” działa tylko dla sesji prowadzonych przez `agent serve`; dla pozostałych tryb „auto” zachowuje się jak „czekaj”;
- strona Workflows nie rysuje faz przebiegu, bo zna je tylko sesja.

## 7. Prywatność i bezpieczeństwo

- nic nie nasłuchuje i nic się nie uruchamia, dopóki użytkownik tego nie włączy (test `nothing_listens_and_nothing_runs_until_it_is_asked_to`);
- żadnych połączeń wychodzących; żadnych zadań w harmonogramie systemu;
- sekrety tylko w `secrets.json` (0600); pole sekretu w formularzu nie jest wypełniane z powrotem; błędy tur przechodzą przez `ade_core::log::redact`;
- porównania tokenów i podpisów w stałym czasie (`ring::hmac::verify`);
- nazwy plików workflow: litery, cyfry, `-_.`, końcówka `.js`, bez plików-kropek; dowiązania symboliczne odrzucane; zapis tylko przy zgodnym hashu wersji, którą strona czytała.

## 8. Wyniki

Wszystko przez `ssh studio`, `RUSTUP_TOOLCHAIN=1.100.1 CARGO_BUILD_JOBS=2`. Lab: `/tmp/ade-t3-6517.S7fUck/automation-lab` (kopia `cp -cR` z `src`, moje pliki dosynchronizowane, okablowanie tylko w kopii). „Centralnie” = przebiegi agenta głównego na mirrorze po okablowaniu, logi `/tmp/ade-t3-6517.S7fUck/studio-*.log`. Testy i kod powstawały razem, więc „czerwone” to pierwsze przebiegi poniżej, a nie testy pisane przed kodem.

### Czerwone → zielone

| # | Przebieg | Wynik | Przyczyna i poprawka |
| --- | --- | --- | --- |
| 1 | lab: `cargo check -p ade-tauri --all-targets --locked` | czerwony | mój błąd w teście `listener.rs` (`Result::filter`), poprawiony; pozostałe błędy w tym przebiegu były cudze (`media/record.rs`, mirror w trakcie zmian) |
| 2 | lab: to samo po ponownej synchronizacji mirrora | zielony, 0 ostrzeżeń w `automations*` | 1 cudze ostrzeżenie (`usage/access.rs`) |
| 3 | lab: `vitest run` na moich 2 plikach | czerwony, 36/38 | pomocnik testu nie dekodował `&#x27;`; przy okazji ostrzeżenie Reacta ujawniło, że `Switch` nie zna `hideLabel` → `aria-label` (poprawka produktu) |
| 4 | lab: to samo | zielony, 38/38 | |
| 5 | centralnie `studio-bind8.log`: `cargo test -p ade-tauri` | czerwony: 60 moich OK, 2 moje FAILED | (a) `workflows_wait_while_labs_is_off…`: test zapisywał `triage.js` dwa razy (błąd testu); (b) `nothing_listens_and_nothing_runs…`: **błąd produktu**, `Listener::drop` nie czekał na koniec pętli accept, port bywał otwarty chwilę po wyłączeniu webhooków → `Drop` dołącza wątek |
| 6 | lab: `cargo test -p ade-tauri --locked automations` (kod sprzed poprawek z p. 5) | czerwony: 61 OK, 1 FAILED | ten sam (a); (b) przeszedł, bo to wyścig |
| 7 | centralnie `studio-web8b.log`: `tsc --noEmit` | czerwony, 9 błędów w `automations*` | unie `X_Serialize \| X_Deserialize` z bindings → `automations-ipc.ts` aliasuje warianty `_Serialize` |
| 8 | lab: `tsc --noEmit`, `oxlint`, `oxfmt --check`, `vitest` po poprawce z p. 7 | zielone w `automations*` (tsc: 0 moich, 5 cudzych w `file-*.test.ts`; vitest 38/38) | |
| 9 | centralnie `studio-web8b.log`: `vitest run` | moje 38/38 zielone | jedyny czerwony plik to cudzy `forge-model.test.ts` |

### Czego nie zweryfikowałem (stan na koniec mojej pracy)

Agent główny poprosił o ciszę na Studio (pomiary pamięci) i zakazał mi dalszych zadań cargo/CEF/Playwright, więc:

- **poprawki z p. 5 (`listener.rs`, `engine_tests.rs`) nie były jeszcze przebiegnięte testami**; są sformatowane (`rustfmt --check` OK) i czekają na centralny przebieg;
- **`cargo clippy --all-targets --locked -- -D warnings` nie przebiegł ani razu na moim module** (mój przebieg anulowałem przed startem); `cargo check --all-targets` nie dał ostrzeżeń w `automations*`, ale to nie to samo;
- **e2e (`ade/web/e2e/automations.e2e.ts`) nie był uruchomiony ani razu**: wymaga zbudowanej aplikacji i okna. Jego selektory i oczekiwania są więc niesprawdzone;
- `cargo fmt --check` dla całego crate'a nie był uruchamiany; moje pliki przechodzą `rustfmt --edition 2024 --check` z `ade/rustfmt.toml`.

### Co testy pokrywają

- `engine_tests.rs` (zegar jako argument, `FakeHost`, katalog tymczasowy): należne i zaległe przebiegi, znacznik przed startem, uzgodnienie po zamknięciu aplikacji, „raz”, pauza/wznowienie/„Run now”, edycja i walidacja, trzy tryby sesji, zajęta sesja (czekaj / kolejka / steer), sesja usunięta i zarchiwizowana, cichy przebieg, usunięcie zadania, ramka i redakcja webhooka, izolacja sekretów, odmowy (404/413/401, rotacja), filtry, powtórki, limit 60/min, scalanie, wstrzymanie przez Labs, ponowienia, równoległość i anulowanie, pominięty przebieg dzienny i retencja, pytania, zepsuty plik, przycinanie;
- `crypto.rs`: wektory NIST (SHA-256) i RFC 4231 (HMAC) na wywołaniach `ring`, weryfikacja podpisu, porównanie, hex;
- `webhook.rs`: placeholdery, neutralizacja, filtry, podpis (wektor z dokumentacji GitHuba), base64;
- `schedule.rs`, `store.rs`, `workflows.rs` (w tym odmowa dla dowiązań symbolicznych i konflikt hasha), `listener.rs` (tylko loopback, odmowy, zwolnienie portu), `session_host.rs` (czytanie rekordów tury, pytania), `automations.rs` (nic nie nasłuchuje domyślnie; bindings zgodne z typami);
- web: `automations-model.test.ts` (19) i `automations-views.test.tsx` (19).
