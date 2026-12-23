# Dostęp klientów: sieć, parowanie, lista i odwoływanie (HOST-01, HOST-03, HOST-04) oraz transport dla MOB-01…MOB-08

Stan z 2026-12-20. Od 2026-12-23 właściciel może też wpuścić urządzenia z sieci lokalnej: [lan-access-w4.md](lan-access-w4.md).

## Zakres i decyzja

Inne urządzenia właściciela (telefon, tablet, drugi komputer) sięgają do sesji, które pokazuje ADE: lista, transkrypt, prompt, odpowiedź na pytanie agenta. Robi to jeden moduł w procesie aplikacji, `client_access`, bez T3 Connect, bez przekaźnika i bez konta. Decyzję i odrzucone warianty opisuje [`docs/adr/0009-client-access.md`](../../docs/adr/0009-client-access.md).

Wzorzec: T3 Code (Nightly) 0.1.18-nightly.20261220.6517, commit `3f4e5a218213c8885d9fe10f2c4478829385e5fc`, źródła w `/tmp/ade-t3-6517.S7fUck/t3` (`apps/web/src/components/settings/ConnectionsSettings.tsx`, `AuthorizedClientsSettings.tsx`, `apps/web/src/routes/pair.tsx`, `packages/contracts/src/auth.ts`, `docs/user/remote-access.md`). UI: `@rokartur/ui` i `@tanstack/react-query` w wersjach z `ade/web/package.json`.

Zasady bezpieczeństwa, niezależnie od danych wejściowych:

- **Domyślnie wyłączone, włącza właściciel.** Dopóki „Client access” jest wyłączone, nic nie nasłuchuje i nic nie jest zapisywane: `~/.agents/app/client-access.json` powstaje przy pierwszym włączeniu, z trybem 0600, a dostęp jest zapisywany jako włączony dopiero wtedy, gdy port naprawdę nasłuchuje. Włączenie, wyłączenie, zmiana portu, usunięcie adresu i „Revoke all” pytają o potwierdzenie i mówią, co się stanie z serwerem i z podłączonymi urządzeniami.
- **Wyłącznie pętla zwrotna.** Serwer wiąże `127.0.0.1` na jednym porcie, nigdy `0.0.0.0`, `::1` ani adres sieci czy tailnetu. Moduł nie uruchamia `tailscale serve`, tunelu, usługi ani żadnego innego procesu i niczego nie zmienia poza własnymi plikami w katalogu aplikacji. Drogę do portu robi właściciel (Tailscale HTTPS przed portem, `ssh -L`, własny proxy) i deklaruje jej adres w ustawieniach.
- **To nie jest gniazdo sesji.** Gniazdo `agent serve` (ADR 0001, 0002, 0006) zostaje gniazdem Unix dla procesów użytkownika. Żadna ścieżka tego modułu do niego nie prowadzi i żadna nie przekazuje żądań do `invoke_handler` Tauri. Urządzenie woła metody jednej zamkniętej tabeli (`api::METHODS`, 41 metod), a każda kończy się w poleceniu, które dla tej samej rzeczy woła okno aplikacji.
- **Dopuszczenie żądania.** `Host` musi być nazwą tego komputera, której cudza strona nie przejmie (`127.0.0.1`, `[::1]`, `localhost`, z dowolnym portem), albo zadeklarowanym adresem. Dwa nagłówki `Host` to odmowa. `Origin`, jeśli jest, musi być tym samym adresem albo zadeklarowanym. Ścieżki API odrzucają `Sec-Fetch-Site` inne niż `same-origin` i `none`. Żadna odpowiedź nie ma nagłówków CORS. To zatrzymuje stronę, która własną nazwą wskazuje na 127.0.0.1 (DNS rebinding), i żądania z cudzych stron. Adres zadeklarowany to `https://`; czyste `http://` tylko dla hosta w sieci prywatnej albo w tailnecie.
- **Parowanie.** Kod jednorazowy: 12 znaków z alfabetu 32 znaków (60 bitów), pokazany jako `XXXX-XXXX-XXXX`, link `<adres>/pair#token=<kod>` (kod we fragmencie, którego nie widzi żaden serwer po drodze) i ten link jako kod QR. Kod działa raz, 5 minut, a błędne kody są spowalniane po ośmiu próbach. Urządzenie dostaje token 256 bitów: przeglądarka jako ciasteczko `HttpOnly; SameSite=Strict` (`Secure` przy HTTPS), inny program w treści odpowiedzi, gdy o to poprosi. Plik trzyma tylko SHA-256 tokenu. Kod i token nie trafiają do logu ani do żadnego pliku: w pamięci żyją w typie `Secret`, który drukuje się jako `Secret(..)`.
- **Zakresy** `orchestration:read` (zawsze), `orchestration:operate`, `diagnostics:read`, `filesystem:read`, ustalone przy parowaniu. Zmiana zakresu to odwołanie urządzenia i nowe parowanie. Zakres jest sprawdzany przed odczytem treści żądania.
- **Wygasanie i odwołanie.** Urządzenie nieużywane 30 dni paruje się ponownie, każde użycie przesuwa termin. Odwołanie działa w tym samym wywołaniu: token przestaje działać, a otwarte strumienie urządzenia kończą się zdarzeniem `revoked`.
- **Uruchamianie programów.** Urządzenie z `orchestration:operate` nie podaje własnego programu ani folderu: nowa sesja i zmiana agenta przyjmują tylko pusty wiersz poleceń (domyślny agent aplikacji) albo dokładnie wiersz agenta, którego aplikacja znalazła w `PATH`, a folder nowej sesji musi być projektem widocznym dla klienta. Polecenia sesji (`/…`), poszerzenie przestrzeni roboczej i ponowne uruchomienie CI zostają przy komputerze.
- **Sesje prywatne** (`agent --no-session`, `SessionMeta.private`, `Event::Started.private`) nie istnieją dla urządzenia: nie ma ich na listach ani w strumieniu, wywołanie z ich identyfikatorem dostaje tę samą odpowiedź co nieznany identyfikator, a szkic i wysyłany plik takiej sesji nie są zapisywane.
- **Limity.** Jedno żądanie na połączenie, `Content-Length` wymagany (treść `chunked` to 501, dwa `Content-Length` to 400), nagłówki do 16 KiB, JSON do 1 MiB, 64 połączenia naraz, 32 strumienie (4 na urządzenie, do 32 sesji w strumieniu), 64 urządzenia, 16 oczekujących linków, 16 adresów, port od 1024. Plik do 100 MiB w kawałkach do 4 MiB, na urządzenie do 32 plików i 512 MiB w drodze; niedokończony plik znika po dobie.

Różnice wobec T3 Code, celowe:

- **„Network access” nie otwiera portu w sieci.** T3 Code wiąże wtedy interfejs sieciowy (`t3 serve --lan`). ADE zostaje na 127.0.0.1 i wymaga drogi zrobionej przez właściciela. Wynika to z ograniczeń zadania i z ADR 0009.
- **Restart.** W T3 Code zmiana „Network access” restartuje serwer aplikacji. W ADE serwer dostępu startuje, zatrzymuje się albo przenosi na nowy port bez restartu aplikacji. Okno potwierdzenia mówi o tym przed zmianą i wymienia urządzenia, które zostaną rozłączone.
- **Zakresy.** Nazwy są z T3 Code (`packages/contracts/src/auth.ts`), ale istnieją tylko cztery, które moduł egzekwuje. Pozostałych czternastu z T3 Code (`settings:write`, `providers:manage`, `environment:maintain`, `preview:operate`, `terminal:read`, `terminal:operate`, `filesystem:write`, `review:write`, `source-control:write`, `access:read`, `access:write`, `relay:*`) nie ma, bo tabela nie zawiera metod, które by je wymagały. Presety w oknie to „Standard” i „Read only”.
- **Tworzenie dostępu.** `t3 pair` i link `t3code://pair` nie mają odpowiednika. Parowanie robi się w ustawieniach, link jest zwykłym `http(s)://…/pair#token=…`.
- **Bez T3 Connect.** Nic nie przechodzi przez serwer pośredni.

## Pliki

| Plik | Zawartość |
|---|---|
| [`ade/tauri/src/client_access.rs`](../../ade/tauri/src/client_access.rs) | Stan `ClientAccess`, typy widoku (serde i specta), 11 poleceń Tauri, `start`, `stop`, `mount`, zdarzenie okna `client-access`, test zgodności typów z `client-access-bindings.ts`. |
| [`client_access/server.rs`](../../ade/tauri/src/client_access/server.rs), [`server_tests.rs`](../../ade/tauri/src/client_access/server_tests.rs) | Nasłuch na `127.0.0.1`, wątek na połączenie, limity czasu i liczby połączeń, zamknięcie portu. Testy na prawdziwych połączeniach TCP. |
| [`client_access/http.rs`](../../ade/tauri/src/client_access/http.rs) | Odczyt żądania HTTP/1.1 (jedno na połączenie), odpowiedzi, zdarzenia SSE, stałe nagłówki. |
| [`client_access/address.rs`](../../ade/tauri/src/client_access/address.rs) | Adresy zadeklarowane i dopuszczenie żądania po `Host` i `Origin`. |
| [`client_access/api.rs`](../../ade/tauri/src/client_access/api.rs), [`api_tests.rs`](../../ade/tauri/src/client_access/api_tests.rs) | Trasy `/client/v1/…`, tabela metod z zakresami, parowanie, ciasteczko, strumień zdarzeń, prompty z kluczem, wysyłanie plików, `Routes` i `Gate` dla modułów. Laboratorium testowe `client_access::testing`. |
| [`client_access/backend.rs`](../../ade/tauri/src/client_access/backend.rs) | Szew `Backend`: produkcyjny `App` woła polecenia aplikacji, testy podstawiają atrapę. Sprawdzane odczyty parametrów (`asked_session`, `asked_switch`, `asked_action`, `asked_ci`, `asked_draft_file`), listy bez sesji prywatnych. |
| [`client_access/model.rs`](../../ade/tauri/src/client_access/model.rs) | `client-access.json`: przełącznik, port, adresy, urządzenia (skrót tokenu), zakończone parowania; kody w pamięci; wygasanie, odwołanie, limit błędnych kodów. |
| [`client_access/hub.rs`](../../ade/tauri/src/client_access/hub.rs) | Strumienie na żywo: kto co śledzi, limity, zakończenie z powodem. |
| [`client_access/uploads.rs`](../../ade/tauri/src/client_access/uploads.rs) | Wznawialne wysyłanie plików do magazynu załączników, tylko dla własnego urządzenia i widocznej sesji. |
| [`client_access/scope.rs`](../../ade/tauri/src/client_access/scope.rs), [`secret.rs`](../../ade/tauri/src/client_access/secret.rs) | Zakresy i ich opisy; kody, tokeny, skróty (`ring`). |
| [`client_access/qr.rs`](../../ade/tauri/src/client_access/qr.rs) | Kod QR linku parowania (tryb bajtowy, poziom M, wersje 1–10) jako ścieżka SVG. Link z kodem nie trafia do żadnego skryptu ani usługi. |
| [`client_access/page.rs`](../../ade/tauri/src/client_access/page.rs), `pair.html`, `pair.css`, `pair.js` | Strona parowania i pliki klienta mobilnego z paczki (`mobile.html`, `assets/`), z własnym CSP. Strona okna (`index.html`) nie jest serwowana. |
| [`ade/web/src/client-access-bindings.ts`](../../ade/web/src/client-access-bindings.ts) | Typy wygenerowane z Rusta (`UPDATE_BINDINGS=1 cargo test -p ade-tauri client_access_bindings`), sformatowane przez oxfmt. |
| [`client-access-ipc.ts`](../../ade/web/src/client-access-ipc.ts) | Wywołania poleceń i `useClientAccess` (TanStack Query, odświeżane zdarzeniem `client-access`). |
| [`client-access-model.ts`](../../ade/web/src/client-access-model.ts), [`client-access-model.test.ts`](../../ade/web/src/client-access-model.test.ts) | Logika bez Reacta: port, presety zakresów, czasy słownie, teksty potwierdzeń, polecenie `ssh -L`. |
| [`client-access-views.tsx`](../../ade/web/src/client-access-views.tsx), [`client-access-views.test.tsx`](../../ade/web/src/client-access-views.test.tsx), [`client-access-fixtures.ts`](../../ade/web/src/client-access-fixtures.ts) | Widoki: przełącznik, port, adresy, wiersz urządzenia, oczekujący link, okno parowania, bilet z kodem, linkiem i QR, potwierdzenie. |
| [`client-access-settings.tsx`](../../ade/web/src/client-access-settings.tsx) | `ClientAccessSettings`: strona ustawień. Bilet żyje tylko w stanie komponentu. |
| [`ade/web/e2e/client-access.e2e.ts`](../../ade/web/e2e/client-access.e2e.ts) | 4 scenariusze na zbudowanej aplikacji i prawdziwym nasłuchu. |

## Jak podłączyć

Zmieniałem tylko własne pliki. Spięcie we współdzielonych plikach zrobił rodzic i jest już w drzewie; w mojej kopii na Studio odtwarza je skrypt `seam.sh` (idempotentny, po pełnej synchronizacji nie dodaje niczego).

`ade/tauri/src/main.rs`:

```rust
mod client_access;
// w builderze, z katalogiem aplikacji
.manage(client_access::ClientAccess::open(&root))
// w setup, poza trybem bench
if let Err(error) = client_access::start(&handle) {
    eprintln!("ade: {}", ade_core::log::redact(&error));
}
// przy RunEvent::Exit, przed onboarding::stop_all
client_access::stop(app);
```

`ade/tauri/src/commands.rs`: 11 poleceń `client_access::client_access_{view,enable,set_port,add_address,remove_address,pair,ticket,cancel_pairing,revoke,revoke_all,rename}`. `ade/tauri/capabilities/default.json`: 11 uprawnień `allow-client-access-*`. `ade/tauri/src/ipc.rs`: `Sessions::tap(label)` zwraca odbiornik rekordów wszystkich sesji, a `forget_window(label)` go zamyka.

`ade/web/src/settings-page.tsx`: `ClientAccessSettings` (bez właściwości) jako strona `access`, w nawigacji „Sharing & access”.

Zależności Cargo: żadnych nowych. Moduł używa `ade-core`, `base64`, `ring`, `serde`, `serde_json`, `specta`, `tauri` i w testach `tempfile`, `specta-serde`, `specta-typescript`, `specta-util`, które `ade-tauri` już ma.

## Kontrakt HTTP (wersja 2)

Prefiks `/client/v1/`. Uwierzytelnienie: `Authorization: Bearer <token>` albo ciasteczko `agent_client_<8 znaków>` (`Path=/client/`, `Max-Age=2592000`). Żądanie z ciasteczkiem inne niż `GET` musi mieć `X-Agent-Client: 1`.

| Trasa | Znaczenie |
|---|---|
| `GET ping` | 204 bez uwierzytelnienia i bez danych. |
| `POST pair` `{"code","label"?,"bearer"?}` | Wymienia kod na urządzenie. Odpowiedź jak `me`; z `bearer: true` zawiera `token` i nie ustawia ciasteczka. |
| `GET me` | `client` (`id`, `label`, `scopes`, `created`, `last_seen`, `expires`), `host` (`id`, `name`, `version`, `features`), `methods` (metody dozwolone zakresami), `limits` i `now`. Przesuwa ciasteczko. |
| `POST unpair` | Urządzenie odwołuje samo siebie; 204 i wyczyszczone ciasteczko. |
| `GET events[?sessions=a,b][&milestones=1]` | SSE: `hello` (to, co `me`, oraz `epoch`, `sessions`, `milestones`), `updates` (rekordy sesji), `sessions` (lista się zmieniła), `prompt` (koniec własnego promptu), `ping` co 15 s; na końcu `revoked` (po odwołaniu) i `bye {"reason": revoked\|expired\|stopped\|lagged}`. |
| `POST call/<metoda>` | Argumenty jak w poleceniu Tauri o tej nazwie. Odpowiedź `{"result": …}`, a `draft_attachment` zwraca bajty. |
| `POST attachments` | Cały plik w treści, `X-Agent-Session` (wymagany), `X-Name-Base64` albo `X-Name`. |
| `POST uploads` `{"name","size","session"}`, `PATCH\|GET\|DELETE uploads/<id>` | Wysyłanie w kawałkach z `Upload-Offset`, wznawiane po przerwie i po restarcie aplikacji. |
| `x/…` i ścieżki zgłoszone przez `Routes::owns` | Moduły podłączone przez `mount`. |
| `GET /`, `/pair`, `/mobile.html` | Klient mobilny z paczki, a gdy paczka go nie ma, strona parowania (`/client-access/pair.css`, `/client-access/pair.js`). Bez tokenu, bez danych o komputerze. |
| `GET /assets/*`, `/licenses/*`, `/mobile*` | Pliki paczki pod własną nazwą. `index.html` okna nie jest wśród nich. |

Błędy: `{"error": {"code", "message", …}}` z kodem HTTP: 400 `invalid`, `bad_request`; 401 `unpaired`, `revoked`, `expired`; 403 `scope` (z polem `scope`), `origin`, `invalid_code`; 404 `unknown_method`, `not_found`; 405 `method_not_allowed`; 409 `conflict`, `busy`, `offset` (z polem `offset`); 413 i 431 `too_large`; 421 `misdirected`; 429 `rate_limited` (z `Retry-After`); 500 `failed`; 501 `unsupported`; 503 `unavailable`.

Metody i zakresy (`api::METHODS`): `orchestration:read`: `sessions`, `sidebar`, `projects`, `agents_on_path`, `activity`, `search_sessions`, `session_records`, `mark_seen`, `attachment_preview`, `draft_attachment`, `session_limits`, `prompt_status`, `forge_list`, `forge_query`, `forge_item`, `forge_repo`, `forge_links`, `forge_ci` (tylko log). `orchestration:operate`: `start_session`, `send_prompt`, `cancel_turn`, `answer`, `save_draft`, `session_action` (tylko `queue` i `steer`), `set_option`, `switch_agent`, `warm_session`, `rewind_session`, `continue_after_setup`, `rename_session`, `file_sessions`, `restore_sessions`, `set_unread`, `link_session`, `unlink_session`, `forge_guide`, `session_failover`, `session_switch_account`. `diagnostics:read`: `usage_summary`, `usage_limits`. `filesystem:read`: `session_files` (nazwy plików w folderze sesji).

## Kontrakt dla modułów (`mount`)

`client_access::mount(app, Arc<dyn Routes>)` oddaje modułowi ścieżki, które zgłasza `Routes::owns(path)`, poza wbudowanymi. Moduł dostaje każde żądanie po dopuszczeniu (`Host`, `Origin`), z `Gate`: `client(&Head)` i `client_of(token)` (te same tokeny i ta sama reguła ciasteczka), `redeem(code, label, kind)`, `require(client, scope)`, `shared(session)` (odmowa dla sesji prywatnej), `call(client, method, params)` (tabela metod i zakresy), `follow(client, …)` (strumień), `sign_out(client)`, `origin`, `loopback`, `encrypted`, `now`. Moduł nie otwiera własnego nasłuchu. Używają tego `external_mcp` i `linked_hosts`. Do testów modułu służy `client_access::testing::{Lab, Request, request, said, update, events_of, NOW}`.

## HOST-01

**„Network access”: włączenie dostępu z innych urządzeń, z informacją o restarcie serwera**

Wiersz: HOST-01

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Moje pliki są nieśledzone, wymienione w sekcji „Pliki”.

Test: `client_access::tests::it_is_off_and_silent_until_the_owner_turns_it_on`; `client_access::model::tests::it_is_off_until_the_owner_turns_it_on_and_opening_writes_nothing`, `turning_it_off_keeps_the_clients_and_drops_the_waiting_codes`, `addresses_are_declared_once_and_removing_one_cancels_its_links`, `a_newer_or_unreadable_file_is_left_alone_and_access_stays_off`; `client_access::server::tests::it_listens_on_this_computer_alone_and_dropping_it_closes_the_port`, `a_port_in_use_is_said_and_no_other_is_taken`, `closing_the_listener_ends_the_open_streams`, `more_requests_at_once_than_it_takes_are_told_to_wait`; `client_access::address::tests::*` (5); `client_access::api::tests::a_request_under_an_undeclared_name_or_from_another_sites_page_is_refused`, `before_the_app_is_attached_and_after_access_is_turned_off_nothing_is_answered`; vitest `client-access-model.test.ts` („turning it on says where the server listens and that nothing reaches it by itself”, „turning it off says the server stops, who disconnects, and that devices stay paired”, „a new port restarts a running server and moves what the owner pointed at it”, „removing an address says what stops and what stays”) i `client-access-views.test.tsx` (grupy „the switch”, „the port”, „the addresses”, „a change that is asked about first”); e2e: „it is off until the owner turns it on, says what that does first, and listens on this computer alone”, „a new port and a removed address are asked about first, and what the owner declares is what answers”.

Porównanie: `ConnectionsSettings.tsx` („Network access”, okna „Enable network access?” i „Disable network access?” z informacją o restarcie, „Reachable at”) wobec `client-access-views.tsx` i `client-access-model.ts`.

Kroki: Uruchomić ADE na tymczasowym HOME. Sprawdzić, że przed włączeniem nic nie nasłuchuje i nie ma pliku ustawień. Kliknąć przełącznik, przeczytać potwierdzenie, anulować, potem włączyć. Sprawdzić port na 127.0.0.1 i brak nasłuchu na adresach sieci. Wysłać żądanie pod niezadeklarowaną nazwą. Zadeklarować adres, usunąć go, zmienić port na zajęty i na wolny. Wyłączyć.

Wynik: Na Studio w nav20 włączenie i wyłączenie serwera, nasłuch lokalny, zmiana portu i usunięcie adresu przeszły w oknie. Wymaga porównania wizualnego.

- Zakres tego dowodu to połowa wiersza: „Network access”. „Local environment” (desktop jako klient zdalny) należy do modułu środowisk i ma dowód w `environments.md`.
- Brzeg „zmiana informuje o restarcie serwera”: okno potwierdzenia mówi przed zmianą, że serwer dostępu startuje („Agent starts a server on this computer only (127.0.0.1)…”), zatrzymuje się („The server stops and its port closes.”) albo restartuje się na nowym porcie („The server restarts on port N.”), i wymienia podłączone urządzenia, które zostaną rozłączone. Aplikacja się nie restartuje, co jest różnicą opisaną wyżej.
- Port zajęty przez inny program: zmiana jest odrzucana słowami aplikacji, a serwer zostaje na starym porcie („It still runs on port N.”). Nowy port jest zajmowany przed zwolnieniem starego.
- Nasłuch tylko na pętli zwrotnej sprawdza test Rust (sonda `::1` i adresu sieci komputera) oraz e2e (połączenie TCP na każdy adres IPv4 interfejsów sieciowych).

## HOST-03

**Jednorazowe kody, linki i QR, wygasanie po 30 dniach bezczynności, zakresy**

Wiersz: HOST-03

Data: 2026-12-20

Rewizja: jak w HOST-01.

Test: `client_access::tests::a_ticket_carries_the_code_the_link_and_a_qr_code_of_the_link`; `client_access::model::tests::a_code_pairs_one_device_once`, `a_code_expires_after_five_minutes`, `wrong_codes_run_out_and_come_back_slowly`, `a_client_unused_for_thirty_days_pairs_again`, `the_last_use_reaches_the_file_in_steps_and_on_flush`, `scopes_are_fixed_at_pairing_and_an_unknown_one_grants_nothing`, `the_file_is_private_and_holds_no_token_and_no_code`; `client_access::secret::tests::*` (5); `client_access::scope::tests::*` (3); `client_access::qr::tests::*` (5); `client_access::api::tests::a_code_pairs_one_browser_once_and_its_token_is_a_cookie_no_script_reads`, `a_pairing_request_reads_strictly_and_wrong_codes_run_out`, `a_client_that_is_no_browser_gets_its_token_in_the_answer_and_no_cookie`, `me_describes_the_client_and_the_computer_and_moves_the_cookie_forward`, `a_cookie_alone_changes_nothing_without_the_pages_own_header`, `every_method_needs_its_scope_before_its_body_is_read_or_the_app_is_asked`, `a_quiet_stream_says_it_is_there_and_ends_when_its_client_is_unused_for_thirty_days`; `client_access::page::tests::*` (4); vitest `client-access-views.test.tsx` (grupy „the pairing dialog”, „a pairing's code, link and QR code”, „a pairing link that waits”) i `client-access-model.test.ts` (grupa „the scopes of a pairing”); e2e: „a device pairs once with a code the owner made, does what its scopes allow, and is gone with the revoke”.

Porównanie: `AuthorizedClientsSettings.tsx` („Create pairing link”, „Client label (optional)”, „Permissions”, „Read only”, „Standard”, „Select at least one permission.”, „Pairing link. Scan to open on another device”, „Copy code only”) i `apps/web/src/routes/pair.tsx` wobec `client-access-views.tsx`, `pair.html` i `pair.js`.

Kroki: Włączyć dostęp. „Create link”, nazwa, zakres „Read only”, utworzyć. Odczytać kod, link i QR. Wysłać błędny kod, potem właściwy, potem właściwy drugi raz. Sprawdzić, co urządzenie może, a czego nie. Przeszukać katalog aplikacji pod kątem kodu i tokenu.

Wynik: Na Studio w nav20 jednorazowe parowanie i kontrola zakresów przeszły w oknie. W próbie z 13 kodami QR CoreImage i Vision odczytały po 13/13 przy 8 px na moduł (logs/qr-decode-pinned.log).

- Kod działa raz i 5 minut. Po użyciu albo upływie czasu znika z okna, a lista oczekujących linków nigdy go nie zawiera.
- Brzeg „kody nigdy nie trafiają do logów”: `Secret` drukuje się jako `Secret(..)`, `PairingTicket` nie ma `Debug`, plik trzyma skrót tokenu, a kodu nie trzyma wcale (test czyta plik). E2e przeszukuje wszystkie pliki pod `<home>/.agents/app`, w tym log aplikacji, pod kątem kodu i tokenu.
- Brzeg „zmiana zakresu wymaga ponownego parowania”: nie ma polecenia zmiany zakresów. Okno parowania mówi „To change them later, revoke the device and pair it again.”. Zakres, którego ta wersja nie zna, niczego nie daje.
- 30 dni bezczynności: termin przesuwa każde użycie, także otwarty strumień. Po terminie urządzenie słyszy `expired` i znika z listy.
- QR: 36 symboli (wersje 1–10, każda na granicy pojemności, i siedem kształtów linków parowania) odczytały dekodery macOS, CoreImage i Vision, przy 3, 4 i 8 pikselach na moduł. Trzynaście z nich przypina test `the_symbols_a_decoder_read_are_the_ones_still_drawn`.
- `t3 pair`, `t3code://pair` i `--scope` w CLI nie mają odpowiednika, co opisuje sekcja o różnicach.

## HOST-04

**Lista i odwoływanie klientów**

Wiersz: HOST-04

Data: 2026-12-20

Rewizja: jak w HOST-01.

Test: `client_access::model::tests::a_revoked_client_is_refused_at_once`, `the_lists_have_limits_and_names_are_one_short_line`; `client_access::hub::tests::revoking_a_client_ends_its_streams_and_only_its`, `streams_are_limited_per_client_and_in_all_and_leave_when_dropped`; `client_access::api::tests::a_stream_starts_with_hello_carries_records_in_order_and_ends_with_the_revocation`, `unpairing_signs_the_device_out_and_clears_its_cookie`; `client_access::server::tests::a_stream_over_a_real_connection_pings_carries_records_and_ends_with_the_revocation`; `client_access::uploads::tests::revoking_a_client_removes_what_it_left_waiting`; vitest `client-access-views.test.tsx` (grupa „a paired device”) i `client-access-model.test.ts` (grupa „a paired device”); e2e: „a device pairs once with a code the owner made, does what its scopes allow, and is gone with the revoke”.

Porównanie: `ConnectionsSettings.tsx` („Authorized clients”) i `AuthorizedClientsSettings.tsx` („Create link”, wiersz klienta z zakresami i czasem ostatniego użycia, „Revoke”, „Revoke others”) wobec `client-access-views.tsx` i `client-access-settings.tsx`.

Kroki: Sparować urządzenie i otworzyć nim strumień zdarzeń. W ustawieniach sprawdzić wiersz: nazwa, zakresy, „Connected now”. Kliknąć „Revoke”. Sprawdzić koniec strumienia i odpowiedź na następne żądanie.

Wynik: Na Studio w nav20 po odwołaniu połączenie zakończyło się i kolejne wywołanie nie miało dostępu. Oddzielny scenariusz potwierdził anulowanie linku terminala.

- Wiersz pokazuje nazwę, zakresy słowami okna parowania, adres parowania, ostatnie użycie albo „Connected now”, termin ponownego parowania i rodzaj klienta, jeśli parował moduł (`agent`, `link`).
- Brzeg „odwołany klient traci dostęp od razu”: `client_access_revoke` usuwa urządzenie i kończy jego strumienie w tym samym wywołaniu. Strumień dostaje `revoked` i `bye {"reason":"revoked"}`, następne żądanie 401 `revoked`. Pliki, które urządzenie zaczęło wysyłać, są usuwane.
- „Revoke all” odwołuje wszystkie urządzenia i kasuje oczekujące linki, po potwierdzeniu.
- Na Unixie uruchomiony Agent udostępnia [listę i odwoływanie dostępów z CLI](owner559.md).

## Transport dla MOB-01…MOB-08

Klient mobilny (`ade/web/src/mobile*`, dowody w `mobile.md`) jest hostowany przez ten moduł: `page.rs` serwuje `mobile.html` i pliki paczki z CSP klienta, a klient woła `/client/v1/…`. Ten dokument nie dowodzi wierszy MOB. Dowodzi transportu, na którym stoją:

- parowanie przez link z fragmentem i ciasteczko (MOB-01): testy z HOST-03;
- prompty z kluczem, które po utracie odpowiedzi nie robią drugiej tury, i wznawialne wysyłanie plików, także po restarcie aplikacji (MOB-02): `a_prompt_is_taken_once_per_key_and_its_end_reaches_the_device_that_sent_it`, `a_session_asked_for_twice_under_one_request_id_starts_once`, `a_file_sent_in_pieces_resumes_where_it_stopped_and_only_for_its_own_device`, `client_access::uploads::tests::*` (8), e2e „a device that may operate sends a prompt and follows its turn…”;
- `host.id` w `me` i `hello`, z którym klient wiąże kolejkę offline (MOB-02);
- listy i szczegóły PR tylko do odczytu oraz `forge_guide` (MOB-04): metody `forge_*` w tabeli;
- `usage_summary` i `usage_limits` pod `diagnostics:read` (MOB-08).

Terminal mobilny korzysta z osobnego zestawu poleceń terminal_* i wymaga dodatkowej zgody właściciela. Polecenia term_* pozostają lokalne. Stan widżetów i pozostałe ograniczenia opisują [widżety](widgets.md) oraz [klient mobilny](mobile.md).

## Dowody

Wszystkie przebiegi na Studio, w izolowanej kopii `/tmp/ade-t3-6517-access-S7fUck` (kopia drzewa ze spięciem, własny `target`, fałszywe HOME), `RUSTUP_TOOLCHAIN=1.100.1`, `CARGO_BUILD_JOBS=2`. Dane testowe są fałszywe: sesje z zasianego indeksu, atrapa aplikacji w testach Rust, fałszywy agent aplikacji w e2e.

Po integracji na Studio w /tmp/ade-t3-6517.S7fUck, przy HEAD 0f671972cccd99a23e75447e19194781da4b5e05 ze zmianami roboczymi, przeszło 5/5 scenariuszy client-access.e2e.ts (studio-nav20-access-b.log). Paczka nav20 ma SHA-256 ee36dd423892a038261fd51189898da40cf4b32c089741a779d608e68eadb925. Test prywatności używa zapisanego polecenia agent serve --no-session. Zestaw nav21-bind-a.log obejmuje 113 testów client_access, w tym odwołanie dostępu podczas odbierania treści żądania.

## Mutacje

Czerwone dowody: każdy strażnik został po kolei wyłączony w kopii źródeł na Studio (`mutants.py`), po czym biegły testy modułu. Strażnik, którego wyłączenie nie oblewa żadnego testu, byłby luką w testach. Wiązanie adresu nasłuchu celowo nie jest mutowane: mutant otworzyłby port na interfejsie sieciowym Studio, czego zadanie zabrania. Zamiast tego test sonduje `::1` i adres sieci.

Archiwalny logs/mutants-2.json potwierdza wykrycie 16 z 18 zmian. Pozostały dwie luki. Dla two-content-lengths test dostarcza teraz pełną treść i sprawdza, czy odrzucenie nastąpiło przed odczytem. Dla bundle-path-plain test sprawdza bezpośrednio wybór trasy, gdyż sam kod 404 mógł oznaczać brak pliku. Wynik powtórki mutacji pozostaje niepotwierdzony.

## Ograniczenia i rzeczy otwarte

Do wykonania pozostały porównania ekranów z T3 Code, próba na fizycznym telefonie i weryfikacja pozostałych platform.
