# Powiązane hosty: linki między komputerami, trasy, mapa, karta zgody, równoważenie i PR (HOST-05, HOST-09, HOST-10, HOST-11, HOST-15, HOST-16)

## Kontrakt integracji

Stan: wersja 4 (20 grudnia 2026, 22:10 UTC). Rdzeń modułu jest zielony w labie na Studio, a UI w testach modułowych web (wyniki w rozdziale „Dowody”). Ten rozdział jest dla orkiestratora: wszystko, co trzeba dopisać w plikach centralnych, żeby moduł działał. Pliki modułu edytuję tylko ja, plików centralnych nie ruszam.

Stan checkoutu o 22:05 UTC: `main.rs`, `commands.rs` (30 poleceń), `ipc.rs`, ACL (30 uprawnień) i wpięcia UI 1–3 (`settings-page.tsx`, `settings-sections.ts`, `tab-content.tsx`) są już zgodne z tym kontraktem. Brakuje wpięcia 4, karty sesji pod wywołaniem narzędzia w transkrypcie (rozdział „Okno”), i przejścia na nowy `Gate` po wylądowaniu `client_access` z rodzajem `link` (rozdział „Przejście na Gate z rodzajem link”).

Zmiany względem wersji 3 (20:55 UTC):

- Sesja uruchomiona przez agenta na powiązanym komputerze jest osiągalna z transkryptu, jak „Read thread” z wiersza narzędzia w T3 Code. Pod zakończonym wywołaniem `environment_start` jest karta „Started a session on X” z przyciskiem „Watch”. Otwiera on tę sesję tylko do odczytu, z „Connect to interact” dla pełnego dostępu. Nowe pliki: `linked-hosts-call.ts`, `linked-hosts-call-card.tsx`, `linked-hosts-watch.tsx`. Wpięcie 4 jest w rozdziale „Okno”.
- Wywołanie jest rozpoznawane w zapisie każdego agenta: `mcp__ade-links__environment_start` (agent CLI, Claude) i `ade-links.environment_start` (Codex). Sesja pochodzi z wyniku: `structuredContent`, tekstu JSON (także w opakowaniu ACP `content`) albo surowego `output`. Karty nie daje wynik oznaczony `isError`, wywołanie w toku albo nieudane, ani to samo narzędzie innego serwera.
- Komputer jest dopasowywany jak w `Hosts::resolve`: id albo id środowiska dokładnie, potem nazwa tutaj albo nazwa własna, bez względu na wielkość liter ASCII. Pusta nazwa nie pasuje do niczego.

Wersja 3 (20:55 UTC) zmieniła względem wersji 2 (19:38 UTC):

- UI gotowe: ustawienia, mapa, karta zgody, sesje i podgląd. Punkty wpięcia są w rozdziale „Okno”.
- `Answer::Link` przyjmuje `pr` i `back`. Na wejściu oba są opcjonalne (`pr` domyślnie `off`, `back` domyślnie `null`), więc stary kształt dalej działa. Dzięki temu karta zgody linkuje z wybranym współdzieleniem PR i, na życzenie właściciela, łączy też z powrotem. Bindingi są wygenerowane ponownie.
- Poprawki z `studio-clippy17b.log`, w źródle i bez wyciszania:
  - `clippy::enum_variant_names`: wariant `Access::FullAccess` nazywa się teraz `Access::Full`, z `#[serde(rename = "full-access")]`. Nazwa na drucie i w TS się nie zmienia.
  - Usunięte nieużywane w produkcji `Access::name`, `access::known_mode` i `place::weight_title`. Testy sprawdzają te nazwy i wagi bez nich.
- Reguła poleceń jest zgodna z `client_access`: tekst, który po przycięciu zaczyna się od `!` albo od `/nazwa` (niepusta, bez kolejnego `/`), trasa odrzuca 403 `command` przy każdym dostępie. W `start` dzieje się to przed utworzeniem sesji, w `send` przed `comply`.
- Pętla zwrotna jest rozpoznawana parsowaniem adresu, nie prefiksem tekstu. `127.evil.tld` nie jest pętlą zwrotną ani w modelu web, ani w `pair_device` (`address::parse(..).loopback()`).
- Zimny start bez kosztów, na pytanie orkiestratora:
  - karta prośby w wątku idzie przez lekką bramkę `LinkRequestsGate` (zmienione wpięcie 3 w „Okno”). Wcześniejszy `LinkRequests` odpytywałby widok co 60 s w każdej karcie sesji;
  - gniazdo mostu narzędzi i nazwa komputera powstają na żądanie;
  - wątek sprawdzania nie budzi się, gdy moduł jest wyłączony albo nic nie jest zlinkowane (albo każdy link już się skończył).
- „Forget” mówi, co stało się po drugiej stronie. `Forgotten.there` zastępuje `Forgotten.answered: bool`: `ended`, `already-ended`, `not-told` (moduł wyłączony tutaj, nic nie wysłano) albo `no-answer`. Link już zakończony tam (odwołany albo wygasły) nie jest kontaktowany. Wcześniej taki przypadek i wyłączony moduł dawały mylące „It did not answer”. Narzędzie `environment_unlink` dalej zwraca `endedThere` (prawda dla `ended` i `already-ended`). Bindingi są wygenerowane ponownie.

Wersja 2 (19:38 UTC) wprowadziła `rustls` z domyślnymi cechami (dostawca aws-lc-rs z wymianą kluczy post-quantum zamiast przestarzałego `rustls::crypto::ring::default_provider`) i rezygnację z wpisu `linked_environments` w `cli/src/settings.schema.json` (uzgodnione z orkiestratorem).

### Decyzja w jednym akapicie

Link to jednokierunkowe upoważnienie komputera A do pracy na komputerze B. Nie ma nowego transportu, demona, tunelu ani portu: A rozmawia z B wyłącznie przez listener `client_access` komputera B, czyli 127.0.0.1 i adresy zadeklarowane przez właściciela (Tailscale HTTPS, `ssh -L`, własny proxy), pod trasami `/client/v1/x/links/*` zamontowanymi przez `client_access::mount`.

- Gniazdo sesji `agent serve` (ADR 0002) nie jest dotykane ani wystawiane.
- Link jest po stronie B klientem `client_access` rodzaju `link` z jedynym zakresem `orchestration:read`. Widać go w „Authorized clients” i można go tam odwołać.
- A nie dostaje nigdy tokenu `client_access`, tylko własny token linku tego modułu. Wysyła go wyłącznie trasie, która wcześniej odpowiedziała na wyzwanie HMAC (`prove`), czyli trasie prowadzącej do tego samego komputera.
- Działania (start sesji, wiadomość, zatrzymanie, tryb) idą tylko trasami `x/links`. Wymuszają one:
  - sufit dostępu linku;
  - płot: poniżej pełnego dostępu link zmienia tylko sesje, które sam uruchomił;
  - brak łańcuchowania.
- Każda strona wyraża zgodę osobno. B wydaje zaproszenie z maksymalnym dostępem i zgodą na PR, A tworzy link z wybranym dostępem.
- Każda strona odwołuje osobno, ze skutkiem natychmiastowym.

### Domyślnie wyłączone i polityka

- Przełącznik „Linked environments” jest w magazynie modułu (`<root>/linked-hosts.json`), domyślnie `false`. Wyłączony oznacza:
  - brak odpytywania i wywołań sieciowych;
  - brak narzędzi agentów;
  - trasy `x/links` odpowiadają 404 `links_off`, a A pokazuje „{name} does not take links now…”.
- Konfiguracja TLS ładuje się leniwie, dopiero przy pierwszym połączeniu https.
- Polityka zarządzana: `{"settings": {"linked_environments": false}}` w `policy.json` (`ade_core::policy::PATH`) blokuje moduł. `LinkedHosts::open` czyta `store.policy`. Blokada działa fail-closed:
  - wolne zostają tylko brak klucza i `true`;
  - `false` i każda inna wartość (`"no"`, `0`, `null`, `{}` itd.) trzymają funkcję wyłączoną;
  - `enable(true)` i `enable(false)` są wtedy odrzucane, a widok pokazuje `enabled: false` z powodem.
- ade-core czyta `policy.json` serde do `ade_core::store::Settings` bez `deny_unknown_fields`, dlatego walidację wartości robi moduł.
- `cli/src/settings.schema.json` opisuje CLI-owy `~/.agents/settings.json`, którego ADE nie czyta. Test `settings_schema_matches_what_save_writes` wymagałby martwego pola w `cli/src/settings.rs`, więc schematu CLI nie zmieniamy.
- Opcjonalnie, centralnie, dla walidacji typu w samym `policy::read`: pole `#[serde(default = "default_true")] pub linked_environments: bool` w `ade_core::store::Settings` i `"linked_environments"` w `OWN_PAGES` (`ade/core/src/settings_page.rs`). Moduł działa z tym i bez tego.

### Zależności (`ade/tauri/Cargo.toml`, `[dependencies]`)

```toml
# HTTPS do linkowanych komputerów: domyślny dostawca rustls (aws-lc-rs, X25519MLKEM768 pierwsze, X25519 dla starszych).
rustls = "0.23"
webpki-roots = "1"
rustls-native-certs = "0.8"
```

- Bez nowych crate'ów w blokadzie: rustls 0.23.48 w `ade/Cargo.lock` już zależy od aws-lc-rs 1.20.0, a są tam też webpki-roots 1.0.12 i rustls-native-certs 0.8.5.
- Już obecne: `ring = "0.17"`, `base64 = "0.23"`, `tempfile = "3"`, `specta` (`=2.0.0-rc.29`), dev-deps `specta-serde`/`specta-typescript`/`specta-util` (`=0.0.16`).
- Po stronie web bez nowych zależności.

### Rust (`ade/tauri/src/main.rs`)

```rust
mod linked_hosts;
// na początku main(), obok "--device-mcp":
if args.get(1).is_some_and(|argument| argument == linked_hosts::mcp::FLAG) {
    return linked_hosts::mcp::run();
}
// PRZED tauri::Builder (store idzie potem do .manage(Mutex::new(store))):
let linked_hosts = linked_hosts::LinkedHosts::open(&root, &store.policy);
// w łańcuchu buildera:
.manage(linked_hosts)
// w setup, w `if bench.is_none()`, PO client_access::start(&handle):
if let Err(error) = linked_hosts::start(&handle) {
    eprintln!("ade: {}", ade_core::log::redact(&error));
}
// RunEvent::Exit, przed client_access::stop:
linked_hosts::stop(app);
```

`FLAG` to `"--linked-hosts-mcp"`. `linked_hosts::start`:

- montuje trasy w `client_access`;
- słucha `client_access::CHANGED`: klient usunięty z „Authorized clients” kończy link od razu;
- uruchamia wątek sprawdzania: co 5 minut, gdy moduł jest włączony i coś jest zlinkowane stąd, sprawdza trasy każdego linku wyzwaniem `prove`, bez tokenu. Gdy moduł jest wyłączony albo nic nie jest zlinkowane, wątek czeka bez budzenia się (`park`), aż obudzi go włączenie modułu albo nowy link. Obciążenie i zgodę na PR pobiera (`load`) tylko przy włączonym równoważeniu albo współdzieleniu PR, więc samo sprawdzanie nie przedłuża 30 dni linku.

Na żądanie, nie przy starcie:

- gniazdo mostu narzędzi agentów `<root>/linked-hosts.sock` (0600) otwiera pierwsza sesja, która może użyć narzędzi (`agent_mcp_server` przy włączonym module);
- nazwę tego komputera (`scutil --get ComputerName` przez `environments::environment_device_name`) sprawdza pierwsze użycie: widok w Ustawieniach, link albo odpowiedź innemu komputerowi. Czeka najwyżej 2 s, poza wątkami runtime'u async.

Start z wyłączonym modułem nie uruchamia więc żadnego procesu, nie tworzy pliku ani gniazda i nie budzi się cyklicznie. Nie otwiera żadnego portu TCP.

### Narzędzia agentów (HOST-11), `ade/tauri/src/ipc.rs`

W `launch_for_session`, w tym samym bloku co `devices` (`if !agents::attaches(&command) && !agents::speaks_codex(&command) && !meta.private`):

```rust
launch.mcp_servers.extend(crate::linked_hosts::agent_mcp_server(app, store, meta));
```

- Sygnatura: `pub fn agent_mcp_server(app: &AppHandle, store: &Store, meta: &SessionMeta) -> Option<Value>`. Wolno ją wołać przy trzymanym locku `Store`, bo nie bierze locka sklepu aplikacji.
- Zwraca `None`, gdy moduł jest wyłączony albo zablokowany, sesja jest prywatna albo ona lub jej przodek (`parent`, `forked_from`) została uruchomiona przez link. Dzięki temu linki się nie łańcuchują.
- Serwer MCP to ten sam plik wykonywalny z `--linked-hosts-mcp` i zmiennymi `ADE_LINKS_SOCKET` oraz `ADE_LINKS_TOKEN`. Token jest na sesję, a nowy zastępuje stary.
- Narzędzia, z kształtem T3 Code: `environment_links`, `environment_link` (karta zgody, wynik `pending`), `environment_unlink`, `environment_sessions`, `environment_session_read`, `environment_start`, `environment_send`, `environment_stop`.

### Polecenia Tauri (`commands.rs`, makro `all!`) i ACL (`capabilities/default.json`)

Wszystkie 30 są `async` i zwracają `Result<_, String>`. Jeśli nie podano inaczej, zwracają `LinkedHostsView`.

| Polecenie | Argumenty | Zwraca |
|---|---|---|
| `linked_hosts_view` | — | `LinkedHostsView` |
| `linked_hosts_enable` | `enabled: bool` | |
| `linked_hosts_link` | `address, code, access: Access, pr: Pr, back: Option<Access>` | `LinkResult` |
| `linked_hosts_link_batch` | `text, access, pr` | `BatchReport` |
| `linked_hosts_forget` | `id` | `Forgotten` (`{label, there}`) |
| `linked_hosts_describe` | `id, name, icon` | |
| `linked_hosts_weigh` | `id, weight: u8` (`id` = `"local"` dla tego komputera) | |
| `linked_hosts_balance` | `enabled` | |
| `linked_hosts_share_prs` | `id, pr` | |
| `linked_hosts_add_route` | `id, address` | |
| `linked_hosts_remove_route` | `id, address` | |
| `linked_hosts_reorder_routes` | `id, routes: Vec<String>` | |
| `linked_hosts_check` | — | |
| `linked_hosts_invite` | `label, access, pr` | `InvitationTicket` |
| `linked_hosts_cancel_invite` | `id` | |
| `linked_hosts_revoke_inbound` | `id` | |
| `linked_hosts_inbound_pr` | `id, pr` | |
| `linked_hosts_place` | — | `Placement` |
| `linked_hosts_sessions` | `id` | `Value` |
| `linked_hosts_projects` | `id` | `Value` |
| `linked_hosts_start` | `id, prompt, cwd, command: Vec<String>` | `Value` (`{session, max_mode, sent, error?}`) |
| `linked_hosts_send` | `id, session, text` | `()` |
| `linked_hosts_stop` | `id, session` | `()` |
| `linked_hosts_records` | `id, session, after: Option<u64>` | `Value` |
| `linked_hosts_follow` | `id, sessions: Vec<String>` (plus `AppHandle`) | `String` (id obserwacji) |
| `linked_hosts_unfollow` | `follow` | `()` |
| `linked_hosts_requests` | `session: Option<String>` | `Vec<RequestView>` |
| `linked_hosts_answer_request` | `id, answer: Answer` | `RequestView` |
| `linked_hosts_pr` | `id, method, params: Value` | `Value` |
| `linked_hosts_connect` | `id` | `Value` (`{link, expires}`) |

ACL: `allow-linked-hosts-<nazwa-z-myślnikami>` dla każdej z 30, od `allow-linked-hosts-view` do `allow-linked-hosts-connect`.

Zdarzenia okna, przez istniejące `core:event:allow-listen`:

- `linked-hosts`: widok się zmienił, payload `null`;
- `linked-hosts-session`: `SessionEvent {follow, link, event, data}`;
- `linked-hosts-request`: `RequestView`.

### Trasy HTTP po stronie B

Wyłącznie `/client/v1/x/links/*`:

- bez tokenu linku: `hello`, `redeem`, `prove`;
- z tokenem linku: `me`, `load`, `sessions`, `projects`, `records`, `start`, `send`, `stop`, `events`, `pr`, `connect`, `back`, `unlink`.

Przyjęcie po nagłówku `Host` i `sec-fetch-site` robi `client_access::handle`, zanim trasa zostanie wywołana. Błędy B wobec obcych adresów są ogólne, więc trasa `back` nie służy do sondowania sieci.

### Typy

`UPDATE_BINDINGS=1 cargo test -p ade-tauri linked_hosts_bindings` zapisuje `ade/web/src/linked-hosts-bindings.ts`. Porównanie pomija układ i separatory, a `.oxfmtrc.json` ignoruje `src/*-bindings.ts`. Plik jest wygenerowany i w drzewie.

### Okno

Pliki web modułu, bez nowych zależności:

| Plik | Zawartość |
|---|---|
| `linked-hosts-ipc.ts` | 30 poleceń, zapytania TanStack, nasłuch trzech zdarzeń |
| `linked-hosts-model.ts` | czyste funkcje: adresy, opisy stanu, mapa, rekordy, komunikaty |
| `linked-hosts-views.tsx` | przełącznik, wiersze, dialogi, wybór dostępu, karta zgody |
| `linked-hosts-map.tsx` | mapa komputerów i linków |
| `linked-hosts-session.tsx` | sesje powiązanego komputera i podgląd sesji tylko do odczytu |
| `linked-hosts-settings.tsx` | kontener `LinkedHostsSettings` i `LinkRequests` |
| `linked-hosts-request-gate.tsx` | `LinkRequestsGate`: lekka bramka karty prośby w każdej karcie sesji |
| `linked-hosts-call.ts` | odczyt wywołania `environment_start` z transkryptu (komputer i sesja), dopasowanie linku jak `Hosts::resolve` |
| `linked-hosts-call-card.tsx` | `LinkedSessionCard`: lekka karta pod wywołaniem, z „Watch” |
| `linked-hosts-watch.tsx` | `WatchLinkedSession`: dialog z sesją tylko do odczytu, ładowany po „Watch” |
| `linked-hosts-bindings.ts` | typy wygenerowane z Rust |
| `linked-hosts-fixtures.ts` | fikstury testów |

Jedyna zależność od pliku innego agenta to `Confirm` z `./client-access-views`.

Wpięcie zajmuje cztery miejsca, wszystkie centralne. Wpięcia 1–3 są w checkoucie od 22:05 UTC. `router.tsx` zostaje bez zmian.

1. `settings-page.tsx`, strona „Environments” (`case "connections"`). Sekcja idzie w tym samym `Suspense`, po `EnvironmentsSettings`, w kolejności z T3 Code (`ConnectionsSettings.tsx`: „Environments”, potem „Linked environments”). Szerokość sekcji jest taka sama jak `EnvironmentsSettings` (`max-w-3xl`), a odstęp daje `.settings-embed`. Nazwy regionów i kontrolek nie powtarzają tych z `EnvironmentsSettings`: równoważenie linków to „Load balancing with linked computers”, z przełącznikiem „Balance load with linked computers” i listą „Weights of linked computers”.

   ```tsx
   const LinkedHostsSettings = lazy(async () => ({
     default: (await import("./linked-hosts-settings")).LinkedHostsSettings,
   }));
   // case "connections":
   <Suspense fallback={waiting(t("Reading environments…"))}>
     <EnvironmentsSettings start={startOn} />
     <LinkedHostsSettings />
   </Suspense>
   ```

2. `settings-sections.ts`, wpis wyszukiwania w `search` strony `connections`, jak `linked-environments` w `settingsSearch.ts` T3 Code. Sekcja ma `id="linked-environments"`, więc `settings-page.tsx` przewija do niej po `#linked-environments`.

   ```ts
   {
     id: "linked-environments",
     targetId: "linked-environments",
     title: msg("Linked environments"),
     searchTerms: [msg("link peer another machine vps agents work there handoff pairing code")],
   },
   ```

3. `tab-content.tsx`: karta prośby agenta o link nad polem wiadomości sesji, która prosiła. Idzie po `<div className="transcript …">` z `ThreadView`, przed `UsageLimitBanner`. Import jest statyczny, bez `lazy` i `Suspense` po stronie wpięcia:

   ```tsx
   import { LinkRequestsGate } from "./linked-hosts-request-gate";
   // po </div> transkryptu:
   <LinkRequestsGate session={id} />
   ```

   Bramka nic nie czyta i niczego nie ładuje, dopóki agent tej sesji nie poprosi:
   - na zimnym starcie nie ma żadnego IPC, bo prośby żyją w Rust tylko w pamięci i po starcie ich nie ma;
   - słucha jednego zdarzenia `linked-hosts-request` na okno, z filtrem po sesji;
   - ciężki moduł (`linked-hosts-settings`) ładuje się na żądanie, gdy przyjdzie prośba tej sesji. Karta czyta wtedy widok i prośby raz, a potem tylko na zdarzenia, bez interwału;
   - interwał (60 s, 5 s przy czekającym zaproszeniu) ma tylko otwarta sekcja w Ustawieniach.

   Okno przeładowane, gdy prośba czeka, pokazuje ją w Settings → Linked environments, a karta wraca przy następnym zdarzeniu tej sesji.

4. `thread-view.tsx` (i opcjonalnie `transcript-model.ts`): karta sesji pod wywołaniem `environment_start`. Idzie w to samo miejsce i według tego samego wzorca co karta Page (`pageOfCall` → `PageCard`):

   ```diff
    import { type Tokens } from "./ipc";
   +import { linkedSessionOfCall } from "./linked-hosts-call";
   +import { LinkedSessionCard } from "./linked-hosts-call-card";
    import { MediaAttachment, MediaImage } from "./media-view";
   …
              {[...row.calls, ...(row.cards ?? [])].map((call) => {
                const page = pageOfCall(call);
   -            return page && <PageCard key={call.id} page={page} onOpen={openBrowser} />;
   +            if (page) return <PageCard key={call.id} page={page} onOpen={openBrowser} />;
   +            const started = linkedSessionOfCall(call);
   +            return started && <LinkedSessionCard key={call.id} started={started} />;
              })}
   ```

   Zmiana w `transcript-model.ts` sprawia, że karta zostaje widoczna w zwiniętej turze i w trybach, które ukrywają wywołania, tak jak karta Page. Bez niej karta jest tylko tam, gdzie widać wiersz wywołania:

   ```diff
   +import { linkedSessionOfCall } from "./linked-hosts-call";
    import { pageOfCall } from "./page-view";
   …
   -/** A call whose result is the user's to see rather than work: a Page the agent sent. Its card shows in a folded turn
   - * and in every mode, as T3 Code keeps its resource cards in sight; only the call's own line hides. */
   +/** A call whose result is the user's to see rather than work: a Page the agent sent, or a session it started on a
   + * linked computer. Its card shows in a folded turn and in every mode, as T3 Code keeps its resource cards in sight;
   + * only the call's own line hides. */
    export function isResult(call: Call) {
   -  return pageOfCall(call) !== null;
   +  return pageOfCall(call) !== null || linkedSessionOfCall(call) !== null;
    }
   ```

   Koszt dla każdego wywołania każdego transkryptu:
   - sprawdzane jest pierwsze słowo tytułu. JSON jest czytany tylko dla zakończonego `environment_start`;
   - `linked-hosts-call.ts` importuje tylko typ `./thread`, a karta tylko `Button`, React i `Icon`;
   - dialog, widok linków i odczyt sesji ładują się dopiero po „Watch”, raz i bez interwału. Tytuł sesji pochodzi z listy sesji tamtego komputera.

   Łatkę sprawdziłem na swojej kopii na Studio. Lokalne pliki centralne zostały bez zmian:
   - `tsc` nie zgłasza błędów w tych plikach;
   - `oxfmt` zostawia linie łatki bez zmian, a dwie różnice formatu w `thread-view.tsx` są tak samo bez niej;
   - `vitest run src/transcript src/thread src/linked-hosts src/page-view` daje 169 ok. Trzy faile w `thread.test.ts` są tak samo bez łatki.

### Przejście na Gate z rodzajem link

Uzgodnione z agentem `client_access`. Do czasu wylądowania (u orkiestratora „nav18”) moduł zostaje przy `client_access_pair`. Po wylądowaniu zmieniam w swoich plikach:

- `Adapter::invite` woła `crate::client_access::pair(&self.app, "link", label, vec!["orchestration:read".into()], None)`.
- Trasy `x/links` pytają `gate.offers_as("link", method)` przed każdym wywołaniem przez `Gate`, a odmowa to 403 `off`.
- `forge_act` i `forge_ci` poza logami nigdy nie pytają `offers_as`. Zostają na ścieżce adaptera: zgoda właściciela „Read and act”, `gate.shared` i płot.
- `Fake::invite` w testach dostaje rodzaj, jeśli `model::pair` go przyjmie.

Po zmianie powtarzam lab z nową kopią `client_access`.

### Testy

- Rust, centralnie: `cargo test -p ade-tauri --locked linked_hosts` (moduł, testy integracyjne A↔B na `client_access::testing::Lab`, adapter i bindingi) oraz `cargo clippy -p ade-tauri --all-targets --locked -- -D warnings`.
- Web, w `ade/web`: `bun run test -- linked-hosts` (7 plików, 85 testów, bez sieci i bez aplikacji).
- E2E, w `ade/web`: `ADE_APP=<zbudowana aplikacja> bun run e2e -- linked-hosts`. Test uruchamia dwie aplikacje A i B na osobnych domach testowych. Rozmawiają przez pętlę zwrotną i listener `client_access` aplikacji B, bez sieci zewnętrznej.

## Wymagania i przypadki brzegowe

Oczekiwany wynik z tabeli parzystości i test, który go sprawdza. Testy integracyjne (`tests::…`) stawiają dwa komputery A i B na prawdziwym `client_access` (Lab) i łączą je przez przełącznicę w pamięci, bez sieci i bez danych użytkownika.

### HOST-05: trasy i tożsamość

Wymagania:

- Wiele tras do jednego komputera. Wygrywa pierwsza, która udowodni tożsamość. Zapisana trasa ma 0,5 s przewagi, a pozostałe startują równolegle.
- „Add route” zapisuje trasę dopiero, gdy prowadzi do tego samego komputera.
- Nazwa i ikona są zmieniane na A.

Testy:

- `race::tests::the_preferred_route_wins_when_it_answers_within_its_head_start`
- `race::tests::a_slow_preferred_route_loses_to_a_fast_one_after_its_head_start`
- `tests::a_route_that_answers_as_another_computer_never_receives_the_key`

Brzeg:

- Niedostępna trasa jest pomijana bez błędu. Gdy żadna nie odpowie, każda mówi dlaczego. Testy: `race::tests::a_route_that_does_not_answer_is_passed_over_without_a_word`, `race::tests::when_no_route_answers_each_says_why_in_order`.
- `http://` jest dozwolone tylko do tego komputera albo w tailnecie, a wpisany tekst nie jest powtarzany, bo może zawierać hasło. Testy: `address::tests::https_anywhere_and_plain_http_only_here_or_in_a_tailnet`, `address::tests::a_route_is_an_origin_and_what_was_typed_is_never_repeated`.
- Przekierowanie nie jest wykonywane. Test: `wire::tests::a_redirect_is_not_followed_and_what_is_not_http_is_unreachable`.

### HOST-09: łączenie, zapominanie, odwoływanie i wygasanie

Wymagania:

- Link powstaje z kodu wydanego przez właściciela B i działa raz. Na B pokazuje się w „Authorized clients” jako `link` tylko do odczytu. Test: `tests::a_code_made_there_links_once_and_shows_under_its_authorized_clients_reading_only`.
- Działa łączenie w obie strony („Also link back”) i „Link several…”. Testy: `tests::also_linking_back_links_that_computer_to_this_one_at_an_address_where_this_one_answers`, `tests::link_several_reports_each_line_and_leaves_a_computer_already_linked_as_it_is`, `batch::tests::*`.
- Ponowne połączenie odnawia link, a stary klucz przestaje działać. Test: `tests::linking_the_same_computer_again_renews_it_and_the_old_key_stops_working`.
- „Forget” na A kończy link na B. Komputer, który nie odpowiada, i tak jest zapomniany. Test: `tests::forgetting_here_ends_it_there_and_a_computer_that_does_not_answer_is_forgotten_anyway`.
- „Revoke” na B kończy link od razu, a A dowiaduje się dlaczego. Usunięcie w „Authorized clients” kończy link bez czekania. Testy: `tests::revoking_there_ends_the_link_at_once_and_this_computer_hears_why`, `tests::a_client_gone_from_client_access_ends_its_link_here_without_waiting`.
- Po 30 dniach bez użycia link wygasa na obu komputerach. Test: `tests::a_link_unused_for_thirty_days_ends_on_both_computers`.
- Zgadywanie kodu jest spowalniane, a kod z „Authorized clients” zamiast z zaproszenia linku nie łączy. Testy: `tests::only_a_code_made_for_a_link_links_and_guessing_is_slowed`, `tests::the_links_key_is_kept_apart_and_opens_nothing_of_client_access`.

Brzeg:

- Powiązania się nie łańcuchują. Test: `tests::links_do_not_chain`.
- Wyłączone A nie odpytuje. Wyłączone B na nic nie odpowiada. Test: `tests::it_is_off_until_turned_on_and_off_there_answers_nothing`, E2E „a link sends text, never a command; read only starts nothing; off there refuses at once”.
- Wyłączony albo bez linków moduł niczego nie uruchamia. Wątek sprawdzania czeka bez budzenia się, a włączenie albo nowy link go budzi. Gniazdo mostu nie istnieje, dopóki sesja nie może go użyć. Testy: `tests::the_looks_wait_without_waking_while_it_is_off_or_nothing_is_linked_and_start_once_something_is`, E2E (brak `linked-hosts.json` i `linked-hosts.sock` przed włączeniem).
- „Forget” mówi, co stało się tam: link zakończony tam, link już zakończony (bez wysyłania czegokolwiek), moduł wyłączony tutaj (nic nie wysłano) albo brak odpowiedzi. Testy: `tests::forgetting_here_ends_it_there_and_a_computer_that_does_not_answer_is_forgotten_anyway`, `tests::forgetting_a_link_that_ended_there_or_while_off_here_sends_nothing_and_says_which`, web `forgottenNotice` w `linked-hosts-model.test.ts`.
- Wyłączenie pyta najpierw, co kończy. Linki zostają, a „Forget”, „Revoke” i „Cancel” zaproszenia działają zawsze, także przy wyłączonym module i pod polityką. Jedynie „Forget” odmawia, gdy plik magazynu się nie czyta. Nowy link, trasa ani zaproszenie wtedy nie powstają. Testy web: „off with links, each can still be ended and none made”, „turning off says what it ends”.
- Cały przebieg w oknie, od kodu do „Forget”, z kluczem tylko w pliku 0600 i nigdzie w widoku, stronie ani pliku widoku. Test: E2E „off until the owner turns it on; a computer links to another with a code made there, and reads it read only”.
- Polityka zatrzymuje moduł fail-closed. Testy: `tests::the_policy_keeps_it_off`, `adapter_tests::a_policy_that_does_not_say_true_keeps_them_off_and_nobody_turns_them_on`.
- Plik magazynu, który się nie czyta, blokuje moduł i nie jest nadpisywany. Pola nowszej wersji są zachowywane, a tylko ten użytkownik czyta plik (0600). Testy: `model::tests::*`.

### HOST-10: mapa

Wymagania:

- „Show computers as” przełącza listę i mapę. Mapa ma ten komputer, komputery linkowane stąd i linkowane tutaj, a linia łączy ten komputer z każdym, z którym ma link. Dane dają `LinkedHostsView.links` i `inbound`.
- Grubość linii mówi o dostępie, a jej `<title>` nazywa go słowami. Linia jest przerywana, dopóki komputer nie odpowiada, a stan (`health`) jest też w nazwie komputera.
- Każdy komputer jest przyciskiem nazwanym tym, czym jest dla tego komputera. Strzałki przechodzą między komputerami, a opis klawiszy jest tekstem dla czytnika (`aria-describedby`).
- Zaznaczenie jest policzone i oznaczone `aria-pressed`, a pod mapą są szczegóły komputera w fokusie.

Testy (`ade/web/src/linked-hosts-map.test.tsx`):

- „each computer is a button named for what it is to this one”
- „a line is as thick as the access, and dashed while its computer does not answer”
- „the selection is counted and pressed, and the details of the computer in focus show under the map”
- „it fits itself until moved, and a map that cannot link offers neither the plus nor Link several…”
- E2E `linked-hosts.e2e.ts`: mapa z dwoma komputerami, bez naruszeń Axe.

Brzeg:

- Bez żadnej maszyny mapa pokazuje pusty stan z przyciskiem „Link a computer”, a zablokowana nie pokazuje żadnego przycisku. Test: „with nothing linked, it says how a computer gets on it”.
- Nazwa, którą komputer nadał sobie sam, jest tekstem, nie znacznikami. Test: „what a computer calls itself is text, even in its name”.

### HOST-11: karta zgody i podgląd sesji

Wymagania:

- Agent prosi o link narzędziem `environment_link`. Właściciel odpowiada na karcie, a agent nie widzi kodu. Test: `tests::an_agent_asks_for_a_link_and_the_owner_answers_without_the_agent_seeing_a_code`.
- Karta zgody jest nad polem wiadomości sesji, która prosiła, i na górze „Linked environments”, dopóki właściciel nie odpowie. Odpowiedź to link istniejący albo nowy, z wybranym dostępem, współdzieleniem PR i opcjonalnym linkiem z powrotem. Testy:
  - `tests::an_answer_links_with_the_pull_request_sharing_and_the_link_back_the_owner_picked`;
  - web: „an agent's request waits at the top until the owner answers”, „each card under the session, Decline possible even off”, „nothing when the session asked for nothing”, „a request is answered with the picked link, or the computer linked now and what to link back”;
  - bramka w karcie sesji: „nothing for a session whose agent asked for nothing”, „a request the app tells of gives its own session the card, and it stays once answered”, „the module loads on demand: the gate imports only React, the event and types, and names the one event”.
- Podgląd sesji powiązanej maszyny strumieniuje jej rekordy i milknie, gdy link się kończy. Testy: `tests::a_followed_session_streams_its_records_and_nothing_once_the_link_ends`, web „its lines as text, and where it runs”, „a turn's end and an error read as such”, E2E (podgląd tylko do odczytu, bez pola wiadomości, bez naruszeń Axe).
- Lista sesji oznacza te uruchomione stąd. Test web: „listed by title and folder, the ones started from here marked”.
- Sesja uruchomiona przez agenta jest osiągalna z transkryptu. Karta pod zakończonym `environment_start` ma „Watch”, który otwiera sesję tylko do odczytu, pod tytułem z listy tamtego komputera. Testy web (`linked-hosts-call.test.tsx`):
  - „the tool of a call, from this server only, as each agent names it”;
  - „its session, from the text the agent CLI, Claude or Codex shows, or from the MCP result itself”;
  - „the computer named by the agent's words, and Watch; nothing of the session until it opens”;
  - „read only, under the title that computer lists, on the link the agent named”;
  - „a session that computer does not list yet still opens, untitled”.
- „Connect to interact” jest tylko dla pełnego dostępu. Przy mniejszym dostępie podgląd mówi, jak sparować to urządzenie w „Client access” tamtego komputera. Testy: `tests::connecting_a_window_is_for_full_access_alone`, web „connecting is one step only with full access; otherwise it says how”.
- Most narzędzi jest wyłącznie użytkownika (0600) i niesie token sesji. Testy: `mcp::tests::*`, `tests::an_agents_bridge_token_names_its_session_and_a_new_one_replaces_it`.

Brzeg:

- Agent na powiązanej maszynie nie przekracza minimum trybu wątku i dostępu linku. Gdy sesja na B ma luźniejszy tryb, przed promptem zostaje przestawiona na najluźniejszy dozwolony. Testy: `tests::a_session_started_through_a_link_runs_in_no_more_than_the_link_and_the_session_that_asked`, `tests::below_full_access_a_link_changes_only_what_it_started_and_in_no_looser_mode`, `access::tests::*`.
- Link wysyła tekst, nigdy polecenie agenta ani linię powłoki: `/compact`, `  /review-pr 12` i `!ls -la` są odrzucane, zanim cokolwiek powstanie. Testy: `tests::a_link_sends_the_agent_text_never_one_of_its_commands_or_a_shell_line`, E2E „a link sends text, never a command; read only starts nothing; off there refuses at once”.
- Link nigdy nie odpowiada na prośby o uprawnienia. Test: `tools::tests::a_record_reads_as_what_was_said_and_a_permission_is_not_for_a_link_to_answer`.
- Link tylko do odczytu niczego nie uruchamia. Testy: `tests::a_read_only_link_reads_and_starts_nothing`, E2E jak wyżej.
- Wyłączony moduł nie przyjmuje karty („Review” nieaktywne, z wyjaśnieniem), ale „Decline” działa. Test web: „each card under the session, Decline possible even off”.
- Karta sesji nie powstaje dla wywołania w toku, nieudanego, z wynikiem `isError`, innego narzędzia, tego samego narzędzia innego serwera (`mcp__other__…`, `other.…`, `mcp__ade-links-2__…`) ani wyniku bez sesji. Testy web: „none for a call still running or failed, an error result, another tool, or a result without a session”, „the tool of a call, from this server only, as each agent names it”.
- Dialog mówi, czemu sesji nie widać: widok jest jeszcze czytany, nie dał się przeczytać, moduł jest tu wyłączony albo komputer nie jest już zlinkowany. W tych stanach do tamtego komputera nic nie idzie. Test web: „why not: still reading, the view failed, off here, or no longer linked”.
- Nazwa komputera jest dopasowywana jak w Rust. Litery spoza ASCII nie są składane, a pusta nazwa nie pasuje do żadnego linku. Testy web: „an id or environment exactly, as the app resolves it”, „its name here or the one it gives itself, in any ASCII case”, „letters outside ASCII match only as written”.
- Karta i odczyt wywołania nie ładują modułu, a ich importy sprawdza test „the card and the call stay small: the dialog and what it reads load once it opens”.

### HOST-15: równoważenie

Wymagania:

- Wagi `Prefer`/`Normal`/`Less often`/`Manual only`. Wygrywa najmniej obciążony względem wagi, a przy remisie ten komputer. Testy: `tests::balancing_starts_where_the_load_is_lightest_by_each_weight`, `place::tests::*`.

Brzeg:

- Komputer często offline (w większość dni znaleziony mniej niż 22 h) jest wybierany tylko wtedy, gdy żaden inny nie może. Testy: `place::tests::a_computer_is_often_offline_when_most_days_it_was_found_less_than_22_hours`, `place::tests::an_often_offline_computer_takes_a_session_only_when_no_other_can`.
- Komputery `Manual only`, niedostępne i tylko do odczytu są pomijane z powodem. Test: `place::tests::manual_unreachable_and_read_only_computers_are_left_out_with_a_reason`.

### HOST-16: współdzielenie PR

Wymagania:

- Opt-in po obu stronach: `Read PRs` albo `Read and act`.
- Tokeny forge nie opuszczają komputera B: A dostaje wyniki, nie poświadczenia.

Brzeg:

- Bez zgody obu stron routing PR jest zablokowany.
- `Read PRs` czyta też logi CI, ale nie uruchamia ponownie zadań.

Testy: `tests::pull_requests_are_shared_only_when_both_computers_allow_it`, `pr::tests::reading_needs_both_sides_and_acting_needs_both_at_read_and_act`, `pr::tests::the_table_is_closed`.

## Bezpieczeństwo (ADR 0002, SECURITY.md)

- Gniazdo sesji nie jest wystawiane. Wszystko idzie przez listener `client_access`, przyjęcie po `Host` i trasy pod `x/links`.
- Żadne narzędzie nie działa bez zgody trybu:
  - sufit = minimum z dostępu linku i trybu sesji, która prosi (nieznany liczy się jak `ask`);
  - sufit zapisywany jest jako `max_mode` sesji od razu po starcie;
  - `check_mode` aplikacji odrzuca prompt powyżej limitu;
  - link nie odpowiada na prośby o uprawnienia;
  - link wysyła tylko tekst: polecenie agenta (`/nazwa`) ani linia powłoki (`!…`) nie przechodzą przy żadnym dostępie, tak samo jak w `client_access`.
- Klucze i tokeny z `~/.agents` nie wyciekają:
  - token linku (256 bitów) leży w `<root>/linked-hosts.secrets.json` (0600) i nigdy nie jest drukowany;
  - B przechowuje tylko jego skrót;
  - token idzie wyłącznie do trasy, która udowodniła tożsamość (HMAC wyzwania kluczem ze skrótu tokenu);
  - błędy przechodzą przez `ade_core::log::redact`.
  - Testy: `secret::tests::*`, `tests::a_route_that_answers_as_another_computer_never_receives_the_key`.
- Brak eskalacji:
  - poniżej pełnego dostępu link zmienia tylko swoje sesje;
  - sesja uruchomiona przez link nie dostaje narzędzi linków;
  - `connect` (para okna) tylko przy pełnym dostępie.
- Niezależne zgody i odwołania: zaproszenie B z maksymalnym dostępem, wybór dostępu na A, osobna zgoda na PR po obu stronach, „Forget” na A i „Revoke” na B.
- Szukanie hostów tylko wśród wybranych: B przy „link back” próbuje wyłącznie podanych adresów, a pętli zwrotnej tylko wtedy, gdy samo żądanie przyszło przez pętlę zwrotną. Obowiązuje limit prób i budżet 30 s. Pętlę zwrotną i tailnet rozpoznaje parsowanie adresu IP, nie prefiks tekstu, więc nazwa w rodzaju `127.evil.tld` nie dostaje zwykłego `http://`.
- Okno nie widzi tokenów: widok, strona i plik widoku nie zawierają klucza linku (sprawdza to E2E), a dialog kodu pokazuje tylko jednorazowy kod parowania wydany przez właściciela.
- Karta pod wywołaniem nie dodaje nic po stronie Rust ani w ACL. Używa tych samych poleceń co Settings → Sessions, a wynik wywołania jest dla niej tylko wskazówką. Sesja otwiera się wyłącznie przez link, który właściciel ma tutaj, w dostępie tego linku, więc spreparowany wynik narzędzia nie otworzy niczego poza linkami właściciela i nie doda uprawnień.

## Dowody

Rewizja: drzewo robocze na bazie `5361bbe1`, pliki modułu niezacommitowane.

- Lab Rust: Studio, `/tmp/ade-t3-6517-linked-hosts-S7fUck`, rustc i cargo 1.99.1, `--offline`. Pliki modułu i `client_access` są kopiowane 1:1 z checkoutu. ade-core i tauri są podmienione na shimy: `event`, `log::redact`, `local_socket`, `policy` jako kopie, a `store` jako kopie pomocników plików. Tauriowa połowa `linked_hosts.rs` (Adapter, 30 poleceń, `adapter_tests`) kompiluje się tylko centralnie. Lab jest biblioteką, więc nie widzi martwego kodu ani `clippy::enum_variant_names` w eksportowanych typach. To pokazuje dopiero centralna kompilacja binarki.
- Web: kopia `ade/web` na Studio (`web-run`), `node_modules` z lustra, bez sieci i bez aplikacji.

| Wiersz | Data | Wynik | Test |
|---|---|---|---|
| HOST-05, HOST-09, HOST-11, HOST-15, HOST-16 (rdzeń) | 2026-12-20 20:51 UTC | 78/78 ok | `cargo test --offline --lib linked_hosts` w labie |
| całość labu | 2026-12-20 20:51 UTC | 167/168 ok | `cargo test --offline`. Jedyny fail to `client_access::api::tests::the_table_and_the_apps_commands_name_the_same_methods`, który czyta `backend.rs` celowo przycięty w labie do traitu; w pełnym crate nie występuje |
| lint Rust | 2026-12-20 20:51 UTC | czysto | `cargo clippy --offline --all-targets -- -D warnings` w labie |
| format Rust | 2026-12-20 20:51 UTC | czysto | `rustfmt --check --edition 2024 --config-path ade/rustfmt.toml` na kopii 1:1 `linked_hosts.rs` i podmodułów |
| bindingi | 2026-12-20 20:49 UTC | wygenerowane ponownie po zmianach `Answer::Link` i `Forgotten.there`, test zgodności ok na sformatowanym pliku | `UPDATE_BINDINGS=1 cargo test linked_hosts_bindings` → `ade/web/src/linked-hosts-bindings.ts` |
| kompilacja centralna | `studio-clippy17b.log` orkiestratora | 4 uwagi w `linked_hosts` (`enum_variant_names`, 3× martwy kod), poprawione w źródle | `cargo clippy -p ade-tauri --all-targets --locked -- -D warnings` |
| web, testy modułowe | 2026-12-20 22:03 UTC | 85/85 ok, 7 plików | `vitest run src/linked-hosts` |
| web, typy | 2026-12-20 22:03 UTC | żadnego błędu w plikach `linked-hosts*` | `tsc --noEmit -p .` |
| web, lint | 2026-12-20 22:03 UTC | 0 ostrzeżeń, 0 błędów, 20 plików | `oxlint src/linked-hosts-*.ts src/linked-hosts-*.tsx e2e/linked-hosts*.e2e.ts` |
| web, format | 2026-12-20 22:03 UTC | czysto | `oxfmt --check` na plikach `linked-hosts*` (bindingi z `printWidth` 120) |
| wpięcie 4, łatka na kopii | 2026-12-20 22:04 UTC | `tsc` czysto w tych plikach, 169 ok. Trzy faile `thread.test.ts` są tak samo bez łatki | `vitest run src/transcript src/thread src/linked-hosts src/page-view` |
| E2E | — | nieuruchomione: wymaga zbudowanej aplikacji (`ADE_APP`), przebieg centralny | `bun run e2e -- linked-hosts` |

Do uzupełnienia po przebiegach centralnych: `cargo test -p ade-tauri --locked linked_hosts` (z `adapter_tests`), clippy `-p ade-tauri`, E2E i porównanie wizualne z T3 Code.

## Rozbieżności względem T3 Code

- Transport. T3 Code łączy własne serwery RPC `peerLinks`. Agent używa istniejącego listenera `client_access`, bez nowego portu i demona, bo tak wymaga ADR 0002 i SECURITY.md. Dla użytkownika różnica jest jedna: na B trzeba mieć włączony „Client access” i adres osiągalny z A (Tailscale HTTPS, `ssh -L`).
- Polityka. Klucz `linked_environments` w `policy.json` zamiast `linkedEnvironments`. Każda wartość inna niż `true` blokuje.
- Zgodność trybu, rozszerzenie Agenta. Gdy sesja na B jest w luźniejszym trybie niż sufit linku, przed promptem jest przestawiana na najluźniejszy dozwolony. Gdy żaden się nie mieści, prompt jest odrzucany z 403 `mode`. Bez tego `check_mode` aplikacji odrzucałby taki prompt bez wyjaśnienia.
- Start z promptem. Gdy sesja powstała, a prompt nie poszedł, wynik zwraca `{session, sent: false, error}` zamiast błędu, żeby sesja nie została osierocona.
- TLS z wymianą kluczy post-quantum (X25519MLKEM768) i fallbackiem X25519.
- Włącznik. W T3 Code „Linked environments” włącza się w Labs danego komputera („turn on Linked environments in its Labs settings”). W Agencie przełącznik jest na górze samej sekcji „Linked environments” w Settings → Environments, domyślnie wyłączony, a polityka może go zablokować.
- Karta zgody. W T3 Code `LinkRequestCard` jest wierszem osi czasu wątku. W Agencie jest nad polem wiadomości sesji, która prosiła, i na górze sekcji ustawień. Transkrypt Agenta to wirtualizowana lista rekordów agenta, a prośba o link nie jest rekordem sesji.
- Podgląd z transkryptu. W T3 Code link „Read thread” ma wiersz każdego narzędzia, które dotyczy powiązanego wątku. W Agencie jest jedna karta pod wywołaniem `environment_start`, tam, gdzie sesja się zaczyna. Agent woła `environment_read` i `environment_wait` wiele razy, a link przy każdym z nich byłby szumem. Te same sesje otwiera też Settings → Environments → Linked environments → Sessions.
- Równoważenie i PR. T3 Code ma jedno „Load balancing” i „Pull request routing” dla wszystkich środowisk. W Agencie linkowane komputery mają własne części „Load balancing with linked computers” i „Pull request sharing” w sekcji „Linked environments”, obok istniejącego „Load balancing” środowisk, bo wagi i zgody linków żyją w magazynie modułu.

## Otwarte

1. Centralnie: wpięcie 4 z rozdziału „Okno” (`thread-view.tsx`, opcjonalnie `transcript-model.ts`). Wpięcia 1–3 są w checkoucie.
2. Centralnie: `cargo test -p ade-tauri --locked linked_hosts` z `adapter_tests` i E2E `ade/web/e2e/linked-hosts.e2e.ts` na zbudowanej aplikacji.
3. Po wylądowaniu `client_access` z rodzajem `link` (nav18): przejście z rozdziału „Przejście na Gate z rodzajem link” i powtórzenie labu.
4. Porównanie wizualne z T3 Code.
