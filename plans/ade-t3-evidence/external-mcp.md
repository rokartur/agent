# Agent w innej aplikacji przez MCP: punkt końcowy, logowanie OAuth, zdarzenia i narzędzia (EXT-01, EXT-02, EXT-03, EXT-05, EXT-06)

## Kontrakt do podpięcia

Ta sekcja jest dla integrującego. Zmieniałem tylko własne pliki (lista w sekcji „Pliki”). Wszystko poniżej dotyczy plików centralnych, których nie dotykałem.

### 0. Kolejność scalenia

Moduł kompiluje się dopiero razem z trzema rzeczami, w **jednym** scaleniu:

1. nowa wersja `client_access` z potwierdzonymi sygnaturami: `client_access::pair(app, kind, label, scopes, address) -> Result<PairingTicket, String>`, `client_access::offers_as(app, kind, method) -> bool`, `Gate::offers_as(&self, kind, method) -> bool`, `Gate::redeem(code, label, kind)`;
2. `mod widgets;` (właściciel MOB-07/08), bo `external_mcp/tools.rs` czyta `crate::widgets::mcp::{SET_TITLE, SET_DESCRIPTION, set_schema, LIST_TITLE, LIST_DESCRIPTION, list_schema, DELETE_TITLE, DELETE_DESCRIPTION, delete_schema}`;
3. `mod external_mcp;`.

Bez (2) nie kompiluje się `external_mcp`. Bez (3) elementy `pub(crate)` w `widgets/mcp.rs` są martwym kodem i `-D warnings` pada. Sekcji `external_mcp/tools.rs` z `/tmp/ade-t3-6517.S7fUck/widgets-integration.diff` **nie** nakładać: trzy narzędzia widżetów są już w moim `tools.rs`, w węższej postaci (sekcja EXT-05/06).

Miejsca styku z `client_access` w moim kodzie: `external_mcp.rs:73` (`offers_as`), `:118` i `:129` (`pair`), `:132` (`client_access_cancel_pairing(app, state, id).await`), `external_mcp/gate.rs:91` (`redeem(code, label, KIND)`), `gate.rs:95` (`offers_as(KIND, method)`). `gate::KIND = "agent"`.

### 1. Rust

`ade/tauri/src/main.rs`:

```rust
mod external_mcp;
// w builderze, obok client_access::ClientAccess::open(&root)
.manage(external_mcp::ExternalMcp::open(&root))
// w setup, w `if bench.is_none()`, po bloku client_access::start(&handle) i po app.manage(diagnostics::init(..))
external_mcp::start(&handle);
// przy RunEvent::Exit, przed client_access::stop(app)
external_mcp::stop(app);
```

`open` niczego nie zapisuje i niczego nie serwuje. `start` nie otwiera nasłuchu: woła `client_access::mount` i podpina zdarzenie okna. Gdy `Diagnostics` nie jest w stanie aplikacji, moduł działa bez narzędzia feedback.

`ade/tauri/src/commands.rs`, 8 poleceń:

```rust
external_mcp::external_mcp_view,
external_mcp::external_mcp_pair,
external_mcp::external_mcp_approve,
external_mcp::external_mcp_deny,
external_mcp::external_mcp_set_webhooks,
external_mcp::external_mcp_allow_webhook_origin,
external_mcp::external_mcp_forget_webhook_origin,
external_mcp::external_mcp_end_subscription,
```

`ade/tauri/capabilities/default.json`, 8 uprawnień: `allow-external-mcp-view`, `allow-external-mcp-pair`, `allow-external-mcp-approve`, `allow-external-mcp-deny`, `allow-external-mcp-set-webhooks`, `allow-external-mcp-allow-webhook-origin`, `allow-external-mcp-forget-webhook-origin`, `allow-external-mcp-end-subscription`.

| Polecenie | Argumenty | Wynik |
|---|---|---|
| `external_mcp_view` | brak | `ExternalMcpView` |
| `external_mcp_pair` | `label: String`, `scopes: Vec<String>`, `address: Option<String>` | `PairingTicket` z kodem rodzaju `agent`; zakres spoza `orchestration:read` i `orchestration:operate` to błąd, nic nie powstaje |
| `external_mcp_approve` | `request: String`, `scopes: Vec<String>` | `ExternalMcpView`; kod powstaje i zostaje w pamięci modułu, klient paruje się dopiero, gdy wróci przeglądarka, która pytała |
| `external_mcp_deny` | `request: String` | `ExternalMcpView` |
| `external_mcp_set_webhooks` | `enabled: bool` | `ExternalMcpView`; wyłączenie kończy wszystkie subskrypcje w tym wywołaniu |
| `external_mcp_allow_webhook_origin` | `url: String` | `ExternalMcpView`; zostaje tylko schemat, host i port |
| `external_mcp_forget_webhook_origin` | `url: String` | `ExternalMcpView`; subskrypcje tego adresu kończą się |
| `external_mcp_end_subscription` | `id: String` | `ExternalMcpView` |

Typy widoku: własny plik `ade/web/src/external-mcp-bindings.ts`, generowany testem `external_mcp::state::tests::external_mcp_bindings_match_the_rust_types` (`UPDATE_BINDINGS=1`). W `ipc.rs` nie trzeba niczego.

Zdarzenie okna: `external-mcp` (`external_mcp::CHANGED`), bez treści. Plik na dysku: `<root>/external-mcp.json` (`ade_core::store::write_json`, plik prywatny), powstaje przy pierwszej rejestracji klienta albo pierwszej zmianie webhooków. Trzyma klucz HMAC rejestracji i ustawienia webhooków. Nie trzyma tokenów, kodów ani subskrypcji.

Cargo: żadnych nowych zależności. Moduł używa `ade-core`, `base64`, `ring`, `serde`, `serde_json`, `specta`, `tauri` (`tauri::Url`) i w testach `tempfile`, `specta-serde`, `specta-typescript`, `specta-util`. Webhook wysyła systemowy `curl`, jak reszta aplikacji.

### 2. Kolumna rodzajów w `api::METHODS`

Narzędzie jest oferowane tylko wtedy, gdy `offers_as("agent", m)` jest prawdą dla każdej metody, którą woła. Pełny zestaw to 22 metody:

`add_project`, `agents_on_path`, `answer`, `cancel_turn`, `file_sessions`, `project_clone_start`, `projects`, `prompt_status`, `remove_project`, `rename_session`, `search_sessions`, `send_prompt`, `session_action`, `session_records`, `set_option`, `set_project`, `set_unread`, `sidebar`, `start_session`, `widget_delete`, `widget_set`, `widgets_list`

oraz `POST /client/v1/attachments` z zakresem operate dla rodzaju `agent` (narzędzie `agent_attachment_prepare_upload` tylko mówi, dokąd klient sam wysyła plik własnym tokenem). Listę przypina test `tools::tests::the_tools_call_these_methods_of_the_table_and_no_other`. Metoda zabrana rodzajowi `agent` ukrywa swoje narzędzia w `tools/list`, w `tool_search` i w ustawieniach („Not offered”), bez zmian po mojej stronie. Trzy metody widżetów istnieją dla `agent` tylko z flagą `AGENT_FEATURE_FLAGS=home_widgets`.

### 3. Web

Wszystko z `@rokartur/ui` i TanStack (Query w kontenerach, Router w trasach). `src/index.css` nie potrzebuje nowej linii: `alert`, `badge`, `button`, `dialog`, `input` i `switch` są już importowane.

`ade/web/src/settings-page.tsx`, strona `access`, pod `<ClientAccessSettings />`:

```tsx
import { ExternalMcpSettings } from "./external-mcp-settings";
<ExternalMcpSettings onManageAccess={/* opcjonalnie: przewiń do „Authorized clients” */} />
```

`ade/web/src/settings-sections.ts`, wiersz wyszukiwania w sekcji `access` (kotwica `id="mcp-url"` jest na nagłówku mojej sekcji, z `tabIndex={-1}`):

```ts
{
  id: "mcp-url",
  targetId: "mcp-url",
  title: msg("Use Agent in another app (MCP)"),
  searchTerms: [msg("mcp url endpoint outside agent assistant oauth connect app tools events webhook")],
},
```

Paleta poleceń: wpis o tytule `WIZARD_TITLE` (`"Use Agent in another app (MCP)"`), który otwiera `<UseInAnotherAppDialog onClose onManageAccess? onReview? />` albo trasę `/connect-agent`.

`ade/web/src/router.tsx` (sprawdzone `tsc` w mojej kopii, `web-tsc-router.log`):

```tsx
import { agentSignInSearch } from "./external-mcp-search";
const ConnectAgentPage = lazyRouteComponent(() => import("./external-mcp-routes"), "ConnectAgentPage");
const ApproveAgentPage = lazyRouteComponent(() => import("./external-mcp-routes"), "ApproveAgentPage");
const connectAgentRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/connect-agent",
  component: function ConnectAgentRoute() {
    const navigate = connectAgentRoute.useNavigate();
    return (
      <ConnectAgentPage
        close={() => void navigate({ to: "/" })}
        review={(request) => void navigate({ to: "/approve-agent", search: { request } })}
      />
    );
  },
});
const approveAgentRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/approve-agent",
  validateSearch: agentSignInSearch,
  component: function ApproveAgentRoute() {
    const navigate = approveAgentRoute.useNavigate();
    const { request } = approveAgentRoute.useSearch();
    return (
      <ApproveAgentPage
        request={request}
        review={(next) => void navigate({ to: "/approve-agent", search: next ? { request: next } : {} })}
        connect={() => void navigate({ to: "/connect-agent" })}
        close={() => void navigate({ to: "/" })}
      />
    );
  },
});
// routeTree: dodać connectAgentRoute i approveAgentRoute
```

Opcjonalnie, w powłoce okna: `<ExternalMcpNotice review={(request) => …} />` z `external-mcp-notice.tsx`. Nic nie rysuje, dopóki żadne logowanie nie czeka.

Nazwy `/connect-agent` w oknie (trasa z haszem) i `/connect-agent` na nasłuchu (strona zgody w przeglądarce) to dwie różne rzeczy pod różnymi originami i nie kolidują.

### 4. Droga dla EXT-04 (CLI hosta)

CLI jest zwykłym klientem OAuth tego samego punktu końcowego, jawnie sparowanym. Nie ma tylnej furtki. Kroki, wszystkie pod `http://127.0.0.1:<port>` z `client_access_view().local`:

1. `POST /oauth/mcp/register` JSON `{"client_name", "redirect_uris": ["http://127.0.0.1:<dowolny port>/callback"], "token_endpoint_auth_method": "none"}` → 201 `{"client_id"}`. Nic nie musi słuchać pod adresem zwrotnym.
2. `GET /oauth/mcp/authorize?response_type=code&client_id=…&redirect_uri=…&code_challenge_method=S256&code_challenge=…&state=…&scope=orchestration:read%20orchestration:operate` → 302 `Location: /connect-agent?request=<22 znaki>`.
3. Zgoda, jedna z dwóch:
   - kod: właściciel robi kod w Ustawieniach (kreator, „Get code”) i podaje go CLI; `POST /oauth/mcp/decision` z nagłówkiem `X-Agent-Client: 1` i JSON `{"request", "decision": "approve", "code": "XXXX-XXXX-XXXX"}`;
   - okno: CLI czeka, odpytując `GET /oauth/mcp/approval?request=…`, aż `result.state` będzie `approved` (właściciel klika w Agent), po czym `POST /oauth/mcp/decision` `{"request", "decision": "continue"}`.
   Odpowiedź: 200 `{"result": {"redirect": "<redirect_uri>?code=…&state=…&iss=…"}}`.
4. `POST /oauth/mcp/token` formularz `grant_type=authorization_code&code=…&code_verifier=…&client_id=…&redirect_uri=…` → `{"access_token", "token_type": "Bearer", "expires_in", "scope"}`. Kod autoryzacji żyje minutę i działa raz.
5. `POST /mcp` JSON-RPC z `Authorization: Bearer <token>`.

Token jest tokenem sparowanego klienta rodzaju `agent`: widać go w „Authorized clients”, odwołanie działa od następnego wywołania (401 `revoked`), a `POST /oauth/mcp/revoke` (`token=…`) pozwala CLI oddać go samemu. Moduł nie przechowuje tokenu; CLI trzyma go u siebie. Dokładnie tę drogę przechodzi z Node `e2e/external-mcp.e2e.ts`.

### 5. Tabela parytetu

Proponowane wpisy: EXT-01, EXT-02, EXT-03, EXT-05, EXT-06 „zaimplementowane, testy modułu zielone w harnessie; build prawdziwego crate'u i E2E po scaleniu”, z odnośnikiem do tego dokumentu. Różnice celowe są w sekcji „Zakres i decyzja”.

## Zakres i decyzja

Aplikacja mówiąca MCP (asystent, inny agent, skrypt) czyta, zaczyna i prowadzi sesje, które pokazuje ADE. Robi to jako **sparowany klient `client_access` rodzaju `agent`**. Moduł nie ma własnego nasłuchu, własnych tokenów ani własnej listy klientów: jego adresy są trasami nasłuchu `client_access` (`mount`), więc znika razem z nim, odpowiada tylko pod adresem dopuszczonym przez `client_access` (`Host`, `Origin`), a aplikacja jest na liście właściciela i odwołuje się ją tam.

Wzorzec: T3 Code (Nightly) 0.1.18-nightly.20261220.6517, commit `3f4e5a218213c8885d9fe10f2c4478829385e5fc`, źródła w `/tmp/ade-t3-6517.S7fUck/t3` (`apps/server/src/auth/McpOAuth.ts`, `apps/server/src/mcp/`, `apps/web/src/components/mcp/UseInAnotherAppDialog.tsx`, `mcpApps.ts`, `apps/web/src/components/auth/ConnectAgentSurface.tsx`, `apps/web/src/routes/connect-agent.tsx`, `approve-agent.tsx`, `docs/user/outside-agents.md`). Materiał zaadaptowany (kroki kreatora, lista aplikacji, układ strony zgody) ma w plikach komentarz z commitem i licencją MIT (`public/licenses/t3-code-MIT.txt`).

Zasady bezpieczeństwa, niezależnie od danych wejściowych:

- **Bez sieci domyślnie.** Punkt końcowy istnieje tylko przy włączonym „Client access”, czyli na `127.0.0.1`. Moduł nie otwiera portu, nie uruchamia tunelu, usługi ani procesu poza `curl` dla webhooka. Aplikacja z chmury dosięgnie komputera tylko przez adres `https://`, który właściciel sam poprowadził i zadeklarował; kreator mówi to wprost („Agent starts no tunnel for you.”) i nie daje wtedy przycisku ani kodu.
- **Token, kod i logowanie tylko po `https://` albo na `http://127.0.0.1`.** Pod zadeklarowanym adresem `http://` w sieci prywatnej `/mcp` odpowiada 403 `insecure_transport`, a OAuth odmawia (`routes::handle`). To brzeg wiersza EXT-01.
- **Zgoda człowieka.** Nic nie paruje się samo. Logowanie wymaga jednorazowego kodu właściciela (12 znaków, rodzaj `agent`, z `client_access`) albo zgody w oknie Agent. Strona zgody w przeglądarce nie zatwierdza bez kodu, a `POST decision` przyjmuje tylko własna strona: nagłówek `X-Agent-Client: 1`, `Origin` równy adresowi, `Sec-Fetch-Site` nie inne niż `same-origin`. Zgoda w oknie ma opóźnienie uzbrojenia 700 ms, poziom dostępu nie jest wybrany z góry, a to, o co prosiła aplikacja, jest tylko pokazane.
- **Faktyczne zakresy.** Aplikacja dostaje `orchestration:read` i, jeśli właściciel tak wybrał, `orchestration:operate`. Nic więcej, kto by nie pytał: `oauth::grantable` odmawia przy tworzeniu kodu (`external_mcp_pair`, `external_mcp_approve`), a `oauth::decision` drugi raz przy wymianie kodu (kod niosący więcej jest odrzucany, klient wylogowany). Zakres ustala właściciel, nie parametr `scope` żądania.
- **To nie jest gniazdo sesji.** Żadna ścieżka nie prowadzi do gniazda `agent serve` (ADR 0002) ani do `invoke_handler` Tauri. Każde narzędzie to jedno lub kilka wywołań zamkniętej tabeli `client_access` przez `Gate::call`, jako ten klient. Bramka sprawdza zakres, rodzaj, politykę i widoczność sesji; moduł niczego do tabeli nie dodaje.
- **Bez poleceń i bez plików.** Nie ma narzędzia, które uruchamia polecenie, otwiera terminal, czyta plik, zatwierdza akcję agenta, ustawia tryb uprawnień albo wysyła polecenie sesji (`/…`). `agent_thread_launch` przyjmuje nazwę agenta z listy zainstalowanych, nie wiersz poleceń. Schematy są zamknięte: nieznany argument to odmowa, nie ciche pominięcie.
- **Sesje prywatne nie istnieją** dla aplikacji: odpowiedź jak dla nieznanego identyfikatora (`thread_not_found`, ten sam tekst), brak na listach, w wyszukiwaniu i w zdarzeniach.
- **Jedyne połączenie wychodzące to webhook.** Domyślnie wyłączony. Właściciel włącza go po potwierdzeniu i wymienia odbiorców (origin: `https://` gdziekolwiek, `http://` tylko na tym komputerze). Odbiorca najpierw odsyła podpisane wyzwanie. Dostawa jest podpisana (Standard Webhooks, HMAC-SHA256), bez przekierowań (`curl -q --max-redirs 0 --proto =https|=http`, adres na końcu), a subskrypcja trwa najwyżej 60 minut. Zdarzenie mówi, że tura się skończyła albo sesja czeka, nigdy co powiedziano.
- **Bez zbierania sekretów.** Kod parowania żyje w stanie okna kreatora i w pamięci `client_access`. Token dostaje tylko klient. `external-mcp.json` nie zawiera tokenów, kodów ani sekretów webhooków (sekret subskrypcji żyje w pamięci). Widok ustawień nie niesie kodu.
- **Kryptografia cudza.** `ring`: HMAC-SHA256 (identyfikator klienta OAuth jako podpisana rejestracja, podpis webhooka), SHA-256 (PKCE S256, identyfikatory), `SystemRandom` (kody, identyfikatory). `base64` do kodowania. Żadnego własnego prymitywu.
- **Limity.** 16 czekających logowań po 10 minut, 32 kody autoryzacji po 60 sekund, 8 adresów zwrotnych na rejestrację, treść JSON-RPC do 1 MiB, 8 jednoczesnych `agent_thread_wait` (do 45 s), bufor 1000 zdarzeń na klienta, 2 strumienie na klienta i 16 łącznie, 8 subskrypcji na klienta i 32 łącznie, 16 originów webhooków, 5 prób dostawy.

Różnice wobec T3 Code, celowe:

- **Bez T3 Connect i bez tunelu** (wiersz CON-10 jest wyłączony). Aplikacje chmurowe wymagają adresu `https://` właściciela. Kreator pokazuje je, ale przy samym `127.0.0.1` mówi, czego brakuje, zamiast udawać.
- **Dwa poziomy dostępu** zamiast „Read only … Supervised … Full access”: „Read only” i „Operate tasks”. T3 Code wiąże poziom z trybem uprawnień agenta; tu aplikacja nigdy nie ustawia trybu ani nie zatwierdza akcji, więc wyższych poziomów nie ma czego dawać. Kreator zaznacza najniższy.
- **30 dni.** T3 Code: logowanie trwa 30 dni. Tu `expires_in` też mówi 30 dni, ale rządzi reguła `client_access`: klient nieużywany 30 dni paruje się ponownie, każde użycie przesuwa termin.
- **Zdarzenia**: trzy rodzaje (`thread.run_settled`, `thread.needs_input`, `thread.input_resolved`). Zdarzeń gości, obserwacji PR i workflow z T3 Code nie ma: pierwsze należą do T3 Connect, pozostałe nie mają kamieni milowych w strumieniu `client_access`.
- **Narzędzia bez odpowiednika**, bo tabela `client_access` nie ma dla nich metody, a zadanie zabrania poszerzania uprawnień: `t3_thread_group`, `t3_queue` (kolejkowanie jest w `agent_thread_send` z `mode: queue`), `t3_thread_transfer`, `t3_thread_force_stop`, `t3_thread_handoff`, `t3_attachment_discard`, `t3_environment_preferences_update`, `t3_worktree_handoff`, `t3_worktree_status`, `t3_worktree_list`, `t3_thread_import`. Mostek `acp-mcp-bridge` / `acp-mcp-call` jest poleceniem CLI i należy do EXT-04.
- **Nazwy** `agent_*` zamiast `t3_*`; sesja nazywa się „thread”, bo to słowo znają klienci narzędzi T3 Code.
- **Aplikacje w kreatorze**: Poke, Claude, ChatGPT, Grok Bot, Muse, Instinct (chmura), OpenClaw, Hermes Agent (lokalne, z poleceniami) i „Something else…”. Gemini pominięty. Gdzie Agent nie ma znaku marki w `brands.ts`, jest monogram. Linki i polecenia są z wzorca; nie były otwierane ani uruchamiane.

## Pliki

| Plik | Zawartość |
|---|---|
| [`ade/tauri/src/external_mcp.rs`](../../ade/tauri/src/external_mcp.rs) | Stan `ExternalMcp`, `open`, `start`, `stop`, 8 poleceń Tauri, zdarzenie `external-mcp`, podpięcie narzędzia feedback z `diagnostics`. Jedyny plik, który zna aplikację. |
| [`external_mcp/gate.rs`](../../ade/tauri/src/external_mcp/gate.rs) | `Routes` dla `client_access::mount` i `Gate` jako `Access`; rodzaj `agent`. |
| [`external_mcp/access.rs`](../../ade/tauri/src/external_mcp/access.rs) | Szew `Access` (bramka, zegar, origin), `Request`, `Answer`; reszta modułu zna tylko to. |
| [`external_mcp/routes.rs`](../../ade/tauri/src/external_mcp/routes.rs) | 13 ścieżek modułu i reguła transportu. |
| [`external_mcp/oauth.rs`](../../ade/tauri/src/external_mcp/oauth.rs) | Metadane (RFC 9728, RFC 8414), rejestracja (RFC 7591, bezstanowa: `client_id` to podpisana rejestracja), `authorize`, `approval`, `decision`, `token` (PKCE S256), `revoke`, `grantable`. |
| [`external_mcp/page.rs`](../../ade/tauri/src/external_mcp/page.rs), `connect.html`, `connect.js`, `connect.css` | Strona zgody: trzy statyczne pliki z własnym CSP, nic z żądania nie jest w nie wpisywane. |
| [`external_mcp/rpc.rs`](../../ade/tauri/src/external_mcp/rpc.rs) | `POST /mcp`: jedna wiadomość JSON-RPC, `initialize`, `ping`, `tools/*`, `events/*`, odmowy. |
| [`external_mcp/tools.rs`](../../ade/tauri/src/external_mcp/tools.rs) | 23 narzędzia, `tool_search` i `tool_call`, narzędzie feedback aplikacji, schematy, sprawdzanie argumentów. |
| [`external_mcp/events.rs`](../../ade/tauri/src/external_mcp/events.rs) | Strumień kamieni milowych na klienta, bufor, kursory, `events/list`, `poll`, `stream`. |
| [`external_mcp/webhooks.rs`](../../ade/tauri/src/external_mcp/webhooks.rs) | `events/subscribe`, `unsubscribe`, wyzwanie odbiorcy, podpis, ponowienia, transport `curl`. |
| [`external_mcp/state.rs`](../../ade/tauri/src/external_mcp/state.rs) | `Shared`, plik ustawień, typy widoku (serde i specta), test zgodności z `external-mcp-bindings.ts`. |
| [`external_mcp/tests.rs`](../../ade/tauri/src/external_mcp/tests.rs), `tests/{oauth,mcp,tools,events,webhooks}.rs` | Stanowisko testowe z atrapą `Access` (fałszywy zegar, fałszywy transport webhooków, bez sieci) i 56 testów zachowania. |
| [`ade/web/src/external-mcp-bindings.ts`](../../ade/web/src/external-mcp-bindings.ts) | Typy wygenerowane z Rusta. |
| [`external-mcp-ipc.ts`](../../ade/web/src/external-mcp-ipc.ts) | 8 wywołań i `useExternalMcp` (TanStack Query, odświeżany zdarzeniami `external-mcp` i `client-access`). |
| [`external-mcp-model.ts`](../../ade/web/src/external-mcp-model.ts), [`external-mcp-model.test.ts`](../../ade/web/src/external-mcp-model.test.ts) | Logika bez Reacta: bramka kreatora, adresy, poziomy dostępu, aplikacje, teksty. 41 testów. |
| [`external-mcp-views.tsx`](../../ade/web/src/external-mcp-views.tsx), [`external-mcp-views.test.tsx`](../../ade/web/src/external-mcp-views.test.tsx), [`external-mcp-fixtures.ts`](../../ade/web/src/external-mcp-fixtures.ts) | Widoki: kroki kreatora, kod z czasem, karta zgody, lista czekających, narzędzia, webhooki. 49 testów. |
| [`external-mcp-settings.tsx`](../../ade/web/src/external-mcp-settings.tsx), [`external-mcp-settings.test.tsx`](../../ade/web/src/external-mcp-settings.test.tsx) | `ExternalMcpSettings`, `UseInAnotherApp`, `UseInAnotherAppDialog`, `ApprovalFlow`, `Decided`. 26 testów (także tras i powiadomienia). |
| [`external-mcp-routes.tsx`](../../ade/web/src/external-mcp-routes.tsx), [`external-mcp-search.ts`](../../ade/web/src/external-mcp-search.ts) | `ConnectAgentPage`, `ApproveAgentPage`, `agentSignInSearch` (przyjmuje tylko 22 znaki base64url). |
| [`external-mcp-notice.tsx`](../../ade/web/src/external-mcp-notice.tsx) | `ExternalMcpNotice`, opcjonalny. |
| [`ade/web/e2e/external-mcp.e2e.ts`](../../ade/web/e2e/external-mcp.e2e.ts) | 4 scenariusze na zbudowanej aplikacji i prawdziwym nasłuchu. |

## Kontrakt HTTP

Wszystkie ścieżki są pod originem nasłuchu `client_access`. `<origin>` to adres, pod którym przyszło żądanie.

| Trasa | Znaczenie |
|---|---|
| `GET /.well-known/oauth-protected-resource`, `…/mcp` | `{"resource": "<origin>/mcp", "authorization_servers": ["<origin>"], "bearer_methods_supported": ["header"], "resource_name": "Agent", "scopes_supported": [read, operate]}` |
| `GET /.well-known/oauth-authorization-server` | Wystawca, adresy `authorize`, `token`, `register`, `revoke`; tylko `code`, `authorization_code`, `S256`, klient publiczny (`none`); `authorization_response_iss_parameter_supported: true` |
| `POST /oauth/mcp/register` | JSON RFC 7591. 201 `{"client_id", …}`. Adres zwrotny: `https://` albo `http://` na `127.0.0.1`, `localhost`, `[::1]` (dowolny port), bez danych logowania i fragmentu. Bez sekretu klienta. |
| `GET /oauth/mcp/authorize` | 302 na `/connect-agent?request=<22 znaki>`. Błąd to strona 400 bez skryptu; przeglądarka nie jest nigdzie odsyłana. |
| `GET /connect-agent`, `/connect-agent/app.js`, `/connect-agent/app.css` | Strona zgody. CSP `default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; frame-ancestors 'none'; form-action 'none'; base-uri 'none'`. |
| `GET /oauth/mcp/approval?request=` | `{"result": {"state": "pending"\|"approved"\|"denied", "app": {"name", "redirect", "loopback"}, "asked", "expires_in"}}`; 404 dla nieznanego. |
| `POST /oauth/mcp/decision` | `X-Agent-Client: 1`. JSON `{"request", "decision": "approve", "code"}`, `"deny"` albo `"continue"`. 200 `{"result": {"redirect"}}`; 400 `invalid`; 403 `origin`; 403 od `client_access` dla złego kodu; 403 `scope` dla kodu z nadmiarem uprawnień; 409 `conflict`, `busy`. |
| `POST /oauth/mcp/token` | Formularz. `{"access_token", "token_type": "Bearer", "expires_in": 2592000, "scope"}`. Błędy OAuth: `invalid_grant`, `invalid_request`, `unsupported_grant_type`. Nieudana wymiana odparowuje klienta, za którego stał kod. |
| `POST /oauth/mcp/revoke` | Formularz `token=`. 200 `{}`; klient jest odwołany. |
| `POST /mcp` | JSON-RPC 2.0, jedna wiadomość, `Authorization: Bearer`. Bez tokenu 401 `unpaired` z `WWW-Authenticate: Bearer resource_metadata="<origin>/.well-known/oauth-protected-resource/mcp"`. Inne metody HTTP: 405. Bez sesji i bez własnego strumienia poza `events/stream`. |

`POST /mcp`: `initialize` (rewizje `2026-07-28`, `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05`; `serverInfo.name` to `agent`), `ping`, `tools/list`, `tools/call`, `events/list`, `events/poll`, `events/stream`, `events/subscribe`, `events/unsubscribe`. Nagłówek `agent-tool-exposure: deferred-proxy` zwęża `tools/list` do `tool_search` i `tool_call`. Nieznane albo nieoferowane narzędzie: błąd JSON-RPC `-32602`. Odmowa narzędzia: wynik z `isError: true` i `structuredContent {"code", "message"}`, z kodami `capability_denied`, `thread_not_found`, `invalid_request`, `thread_busy`, `conflict`, `rate_limited`, `target_required`, `provider_unavailable`, `feedback_refused`, `orchestration_error`. Kody własne: `-32020` nagłówek niezgodny z treścią, `-32022` rewizja, `-32023` brak zdarzenia lub subskrypcji, `-32024` zabronione, `-32025` limit, `-32026` nieobsługiwane (webhooki wyłączone), `-32027` odbiorca nie przeszedł sprawdzenia.

Zdarzenia: `events/poll {name, cursor, maxEvents?, maxAgeMs?, arguments?: {threadIds, projectIds, includeSubagentChildren}}` → `{events, cursor, truncated, hasMore, nextPollMs}`. Zdarzenie: `{eventId, name, timestamp, cursor, data: {id, type, occurredAt, projectId, threadId, …}}`. `events/subscribe {name, delivery: {mode: "webhook", url, secret: "whsec_<base64 24–64 bajtów>"}, ttlMs?}`. Dostawa: `POST` z `webhook-id`, `webhook-timestamp`, `webhook-signature: v1,<base64 HMAC-SHA256("id.timestamp.treść")>`, `x-mcp-subscription-id`; treść `{eventId, name, timestamp, data, cursor}`. Wiadomości sterujące: `{"type": "verification", "challenge"}` (odbiorca odsyła `{"challenge"}`), `gap`, `terminated`.

## Narzędzia

| Narzędzie | Zakres | Metody tabeli |
|---|---|---|
| `agent_thread_list` | read | `sidebar` |
| `agent_thread_read` | read | `session_records`, `sidebar` |
| `agent_thread_search` | read | `search_sessions` |
| `agent_thread_wait` | read | `session_records`, `prompt_status` |
| `agent_pending_request` | read; odpowiedź wymaga operate | `session_records`, `answer` |
| `agent_thread_configure` | read; ustawienie wymaga operate | `session_records`, `set_option` |
| `agent_project_list`, `agent_project_read` | read | `projects` |
| `agent_environment_read` | read | `agents_on_path` |
| `agent_widget_list` | read | `widgets_list` |
| `agent_thread_launch` | operate | `projects`, `agents_on_path`, `start_session`, `rename_session`, `send_prompt` |
| `agent_thread_send` | operate | `send_prompt`, `session_action` (`queue`, `steer`) |
| `agent_thread_interrupt` | operate | `session_records`, `cancel_turn` |
| `agent_thread_update` | operate | `rename_session` |
| `agent_thread_organize` | operate | `file_sessions`, `set_unread` |
| `agent_attachment_prepare_upload` | operate | żadna; mówi, dokąd klient wysyła plik |
| `agent_thread_send_attachments` | operate | `send_prompt` |
| `agent_project_create`, `_update`, `_delete`, `_clone` | operate | `add_project`, `set_project`, `remove_project`, `project_clone_start` |
| `agent_widget_set`, `agent_widget_delete` | operate | `widget_set`, `widget_delete` |
| `agent_feedback` (narzędzie aplikacji) | operate | `Diagnostics::feedback_tool`; tryb wyłączony i sesję prywatną odrzuca samo |
| `tool_search`, `tool_call` | jak narzędzie wewnątrz | jak narzędzie wewnątrz |

## EXT-01

**Punkt końcowy `/mcp`, kreator „Use Agent in another app (MCP)” i „MCP URL”**

Wiersz: EXT-01

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Moje pliki są nieśledzone, wymienione w sekcji „Pliki”.

Test: `external_mcp::tests::oauth::discovery_names_this_address_and_only_public_clients_with_s256`, `oauth_and_the_endpoint_refuse_plain_http_outside_this_computer`, `registration_signs_a_client_and_refuses_a_redirect_that_leaves_https_or_this_computer`, `a_registration_survives_a_restart_and_a_forged_one_never_reaches_a_redirect`; `tests::mcp::the_endpoint_needs_a_token_and_says_where_one_is_given`, `initialize_agrees_a_version_and_declares_tools_and_events`, `only_a_post_of_one_json_rpc_message_is_answered`, `the_headers_of_a_request_must_agree_with_its_body`; `routes::tests::only_the_listed_addresses_are_this_modules`; `oauth::tests::a_redirect_is_https_or_this_computer_and_carries_no_credentials`, `a_loopback_redirect_matches_on_any_port_and_nothing_else_is_loose`; `access::tests::*` (2); `state::tests::*` (4); vitest `external-mcp-model.test.ts` (grupy „the gate”, „the addresses”, „the apps”), `external-mcp-views.test.tsx` („why the wizard cannot run”, „the steps”, „which app”, „a value to copy”, „handing the app the address”), `external-mcp-settings.test.tsx` („the Settings section”, „the wizard”, „the page that connects an app”); e2e „the endpoint is there only while client access is on, and tells an app how to sign in”, „the wizard hands an app the address and a one-time code that signs in one app, once”.

Porównanie: `UseInAnotherAppDialog.tsx` i `mcpApps.ts` (kroki App, Access, Connect; lista aplikacji; „Set up another way”) oraz `ConnectionsSettings.tsx` („MCP URL”) wobec `external-mcp-views.tsx`, `external-mcp-model.ts` i `external-mcp-settings.tsx`; `McpOAuth.ts` wobec `oauth.rs`.

Kroki: Uruchomić ADE na tymczasowym HOME. Sprawdzić widok przed włączeniem dostępu i brak pliku ustawień. Otworzyć Ustawienia → „Sharing & access”. Włączyć dostęp. Odczytać „MCP URL”. Pobrać oba dokumenty odkrywania. Wysłać `POST /mcp` bez tokenu, z błędnym tokenem i pod obcą nazwą hosta. Otworzyć kreator, wybrać aplikację chmurową, potem „Something else…”. Wyłączyć dostęp.

Wynik: testy modułu i scenariusze funkcjonalne nav21 przeszły na Studio. Przebiegi opisuje sekcja o integracji z oknem. Pełne porównanie wizualne pozostaje otwarte.

- Brzeg „OAuth odrzuca czysty `http://` poza `localhost`”: pod zadeklarowanym adresem `http://` `/mcp` odpowiada 403 `insecure_transport`, a każda trasa OAuth odmawia. Adres zwrotny klienta `http://` poza pętlą zwrotną jest odrzucany przy rejestracji.
- `t3 mcp url [--json]` należy do EXT-04 (CLI). Adres dla CLI to `client_access_view().local` z dopisanym `/mcp`.
- Kreator nie tworzy kodu, dopóki właściciel nie kliknie „Get code”, a poprzedni kod jest unieważniany, gdy powstaje nowy.

## EXT-02

**Logowanie OAuth z parowaniem i zakresem, 30 dni, odwoływanie**

Wiersz: EXT-02

Data: 2026-12-20

Rewizja: jak w EXT-01.

Test: `tests::oauth::authorize_keeps_a_sign_in_for_the_owner_and_refuses_what_it_cannot_show`, `a_sign_in_code_approves_once_and_the_token_is_the_paired_client`, `a_wrong_code_approves_nothing_and_says_so`, `a_code_that_carries_more_than_an_outside_app_is_given_pairs_nothing`, `an_authorization_code_works_once_and_a_failed_exchange_unpairs_what_it_stood_for`, `an_authorization_code_lasts_a_minute_and_then_unpairs_its_client`, `deny_sends_the_client_an_error_and_pairs_nothing`, `approval_in_the_window_waits_for_the_browser_that_asked`, `a_decision_comes_from_the_consent_page_or_not_at_all`, `revoking_a_client_stops_it_at_its_next_call`, `waiting_sign_ins_are_few_and_short_lived`, `the_consent_page_is_static_and_loads_nothing_from_elsewhere`; `oauth::tests::an_outside_app_is_given_reading_and_operating_and_nothing_else`, `a_pairing_code_is_twelve_symbols_however_it_is_typed`; `page::tests::the_page_runs_only_its_own_script_and_a_refusal_runs_none`; vitest `external-mcp-model.test.ts` („what an app may be given”, „a code's time left”, „a sign-in that waits”, „the apps that are connected”), `external-mcp-views.test.tsx` („what the app may do”, „the code that approves a sign-in”, „a sign-in to answer”, „the sign-ins that wait”), `external-mcp-settings.test.tsx` („answering a sign-in”, „the page that answers a sign-in”, „the window's notice”); e2e „an app signs in with the owner's answer in the window, reads what it was given, and is gone with the revoke”, „the wizard hands an app the address and a one-time code that signs in one app, once”.

Porównanie: `ConnectAgentSurface.tsx`, `routes/connect-agent.tsx`, `routes/approve-agent.tsx` (kto prosi, dokąd idzie dostęp, wybór poziomu, „Approve”/„Deny”, opóźnienie przycisku) wobec `connect.html`/`connect.js`, `ApprovalCard` i `external-mcp-routes.tsx`.

Kroki: Zarejestrować klienta i wywołać `authorize`. Sprawdzić, że strona nie zatwierdza bez kodu i że obca strona nie odpowiada za właściciela. W Ustawieniach otworzyć czekające logowanie, wybrać „Read only”, zatwierdzić. Dokończyć z przeglądarki (`continue`), wymienić kod na token, wymienić drugi raz. Wywołać narzędzia w zakresie i poza nim. Odwołać klienta. Osobno: kod z kreatora, kod urządzenia, kod zgadnięty, kod użyty drugi raz, `revoke` tokenu.

Wynik: jak w EXT-01.

- Brzeg „odwołany klient traci dostęp od następnego wywołania”: 401 `revoked` z nagłówkiem, który mówi, gdzie zalogować się ponownie. Strumienie i subskrypcje klienta kończą się.
- Zatwierdzenie w oknie nie paruje od razu: kod parowania czeka w pamięci, aż wróci przeglądarka, która pytała, i wygasa jak każdy kod `client_access`. Klient powstaje dopiero przy `decision`. Jeśli nikt nie wymieni kodu autoryzacji w ciągu minuty, klient jest odparowywany przy następnym żądaniu do modułu (`oauth::sweep`).
- Kod rodzaju `agent` nie paruje urządzenia, a kod urządzenia nie loguje aplikacji. Oba kierunki egzekwuje `client_access`; E2E sprawdza oba.
- Zakres wybiera właściciel. W E2E aplikacja prosi o operate, właściciel daje read, a token niesie read.

## EXT-03

**Zdarzenia `io.modelcontextprotocol/events`: poll, stream, webhook**

Wiersz: EXT-03

Data: 2026-12-20

Rewizja: jak w EXT-01.

Test: `tests::events::*` (9: lista, poll od teraz, przepełnienie bufora, strumień zakończony za opóźnienie, pytanie i odpowiedź, zawężanie, uprawnienie do odczytu, strumień z biciem serca i końcem przy odwołaniu, wznowienie z kursora z luką); `tests::webhooks::*` (6: nic przed włączeniem i wskazaniem hosta, wyzwanie i godzina najwyżej, dostawa podpisana i ponawiana, koniec z dzierżawą, klientem albo przełącznikiem, odbiorca bez wyzwania, limit na klienta); `events::tests::*` (3); `webhooks::tests::*` (3); vitest `external-mcp-model.test.ts` i `external-mcp-views.test.tsx` (grupy „webhooks”); e2e „an app that may operate runs a turn through its tools and follows it by poll and by webhook, and runs nothing of its own”.

Porównanie: `apps/server/src/mcp/McpWebhookTransport.ts` i opis w `docs/user/outside-agents.md` (poll, stream, webhook HTTPS, dzierżawa do godziny, 1000 kamieni milowych) wobec `events.rs` i `webhooks.rs`.

Kroki: Jako klient z operate odczytać `events/list` i `events/poll` od teraz. Spróbować `events/subscribe` przy wyłączonych webhookach, po włączeniu bez odbiorcy i po dodaniu odbiorcy. Sprawdzić podpisane wyzwanie. Wysłać prompt, poczekać na koniec tury, odczytać zdarzenie przez poll i u odbiorcy. Wyłączyć webhooki i sprawdzić, że nic więcej nie przychodzi.

Wynik: jak w EXT-01.

- Brzeg „przepełnienie bufora jest sygnalizowane, nie ciche”: poll zwraca `truncated: true`, strumień wysyła powiadomienie o luce, webhook dostaje wiadomość `gap`. Kursor obcego albo zbyt starego strumienia jest „stale” i też daje `truncated`.
- Limit godziny: `ttlMs` jest przycinany do 1–60 minut (domyślnie 15). Odnowienie to ponowne `events/subscribe` z tymi samymi danymi.
- T3 Code dopuszcza lokalny webhook zmienną `T3CODE_MCP_WEBHOOK_ALLOWED_HOSTS`. Tu origin `http://` na tym komputerze dodaje właściciel w ustawieniach, jak każdy inny.
- Zdarzenie nie niesie treści rozmowy; E2E sprawdza, że prompt nie występuje w zdarzeniu ani w dostawie.

## EXT-05

**Rejestr narzędzi z odroczonym odkrywaniem i ukrycie narzędzi kontekstu wątku**

Wiersz: EXT-05

Data: 2026-12-20

Rewizja: jak w EXT-01.

Test: `tests::tools::the_tools_listed_follow_what_the_client_was_paired_for`, `a_tool_past_the_clients_scopes_is_refused_before_the_app_hears_of_it`, `tools_that_act_as_a_thread_inside_the_app_do_not_exist_here`, `thread_list_is_the_sidebar_a_client_may_see`, `thread_read_pages_the_transcript_and_cuts_long_text`, `thread_send_starts_an_idle_session_and_steers_or_queues_a_working_one`, `pending_request_answers_a_question_and_never_approves_an_action`, `thread_configure_shows_the_options_and_never_sets_a_mode`, `organize_update_and_interrupt_are_the_apps_own_actions`, `thread_wait_returns_when_the_turn_ends_or_the_time_is_up`, `a_client_that_defers_its_tools_searches_and_calls_through_two`, `search_environment_and_attachments_stay_inside_the_table`, `the_apps_feedback_tool_is_passed_on_to_a_client_that_may_operate_and_to_no_other`, `a_feedback_report_reaches_the_app_only_about_a_thread_the_client_may_see`, `an_action_the_table_keeps_from_outside_apps_is_refused_while_reading_still_works`, `settings_mark_a_tool_as_offered_only_when_client_access_lets_an_outside_app_call_it`; `tools::tests::*` (4); vitest grupy „the tools” i „the tools an app gets”; e2e scenariusze 2 i 4.

Porównanie: `apps/server/src/mcp/toolkits/{thread,orchestrator,attachment,environment,toolSearch}/tools.ts` i `McpToolExposure.ts` wobec `tools.rs`.

Kroki: Jako klient z read wylistować narzędzia zwykle i z `agent-tool-exposure: deferred-proxy`. Wyszukać narzędzie, wywołać je przez `tool_call`. Wywołać narzędzie spoza zakresu wprost i przez `tool_call`. Wywołać narzędzie, które nie istnieje. Odczytać sesję wspólną i prywatną.

Wynik: jak w EXT-01.

- Brzeg „narzędzia kontekstu wątku są ukryte przed klientami zewnętrznymi”: ich tu po prostu nie ma. Test wymienia nazwy (`delegate_task`, `task_status`, `task_cancel`, `request_secret`, `html_render`, `html_preview`, `preview_open`, `preview_act`, `device_open`, `device_list`, `create_threads`, `schedule_task`, narzędzia worktree, handoff i `force_stop`) i sprawdza dla klienta ze wszystkimi czterema zakresami, że żadnej nie da się wywołać, wprost ani przez `tool_call` (`-32602`), i że aplikacja o żadnej próbie nie usłyszała. Co jest na liście, przypina `the_tools_listed_follow_what_the_client_was_paired_for`.
- `tool_call` jest wywołaniem tego samego narzędzia: te same uprawnienia, ta sama odmowa. `tool_search` nie znajduje narzędzia, którego klient nie może wywołać.
- Mostek `acp-mcp-bridge`/`acp-mcp-call` należy do CLI (EXT-04).
- Narzędzie, które czyta i działa (`agent_pending_request`, `agent_thread_configure`), przy metodzie działającej zabranej rodzajowi `agent` zostaje w wersji tylko do odczytu; ustawienia pokazują „Reads only”.

## EXT-06

**Narzędzia projektów i `agent_thread_launch`**

Wiersz: EXT-06

Data: 2026-12-20

Rewizja: jak w EXT-01.

Test: `tests::tools::thread_launch_starts_one_session_for_one_client_request_id`, `project_tools_read_the_projects_and_change_one_only_when_the_gate_offers_that`, `widget_tools_exist_only_while_client_access_gives_an_outside_app_their_methods`, `a_widget_tool_is_one_call_of_its_method_as_the_client_and_hands_back_what_the_method_said`, `a_widget_tool_takes_no_thread_and_no_client_from_an_app_and_refuses_in_the_methods_words`; `tools::tests::a_key_made_of_a_request_id_is_the_same_each_time_and_fits_the_gate`, `the_tools_call_these_methods_of_the_table_and_no_other`; e2e scenariusz 4.

Porównanie: `apps/server/src/mcp/toolkits/project/tools.ts` wobec `tools.rs` (`agent_project_*`, `agent_thread_launch`).

Kroki: Jako klient z operate wywołać `agent_thread_launch` z nazwą agenta, która jest wierszem powłoki, i sprawdzić, że nic nie powstało. Wysłać wiadomość z `clientRequestId`, poczekać na koniec tury, wysłać tę samą jeszcze raz. Dodać argumenty `command`, `cwd`, `env` do wywołania i sprawdzić odmowę.

Wynik: jak w EXT-01.

- Brzeg „`t3_thread_launch` deduplikuje po `clientRequestId`”: klucz żądania to `mcp-` i 40 znaków SHA-256 z `clientRequestId` i rodzaju wywołania (dla wiadomości także identyfikatora sesji), przekazywany bramce jako `requestId` sesji i `key` promptu. Bramka wiąże klucz z klientem, więc dwie aplikacje z tym samym identyfikatorem żądania sobie nie przeszkadzają. To samo żądanie daje tę samą sesję i ten sam `runId`. `agent_thread_list` z `clientRequestId` znajduje sesję po zgubionej odpowiedzi.
- Projekt to folder z listy aplikacji; folder spoza niej i agent spoza listy zainstalowanych są odrzucane przed wywołaniem bramki, a bramka odrzuca je drugi raz.
- Narzędzia widżetów: tożsamość autora bierze metoda z klienta bramki, nigdy z argumentu. `agent_widget_set` przekazuje tylko `id`, `title`, `elements`. Przyciski z promptem albo zadaniem i cudze widżety odrzuca metoda właściciela MOB-07/08, także przy bezpośrednim wywołaniu `/client/v1/call/widget_*`, którego moja warstwa nie widzi.
- `t3_thread_import` i narzędzia worktree nie mają odpowiednika (sekcja „Zakres i decyzja”).

## Dowody

Wszystko liczone na Studio, w mojej kopii `/tmp/ade-t3-6517-extmcp-S7fUck`. Lokalnie niczego nie budowałem, nie testowałem i nie formatowałem. Dane są sztuczne: adresy `*.example.test` i `127.0.0.1`, fałszywy zegar, fałszywy transport webhooków (testy Rust nie otwierają żadnego połączenia), sesje z zasianego indeksu i fałszywy agent aplikacji w E2E.

Rust: mały crate `rust/` (`extmcp-check`) z moimi prawdziwymi plikami, atrapami `tauri`, `ade-core`, `client_access` (z prawdziwymi `http.rs`, `hub.rs`, `scope.rs`) i `diagnostics` oraz prawdziwym `widgets/mcp.rs` bez jego testów. 96 testów to 78 moich i 18 własnych testów tych trzech plików `client_access`.

| Krok | Czerwone | Zielone |
|---|---|---|
| Szkielet: oczekiwania i przypadki ujemne przed implementacją | 48 failed, 20 passed (`red.log`) | 84 passed, 1 failed (`rust/green-1.log`), potem komplet |
| Narzędzie feedback aplikacji | 85 passed, 2 failed (`rust/red-feedback.log`) | 87 passed (`rust/green-2.log`) |
| Akcja zabrana rodzajowi `agent`, odczyt zostaje | 87 passed, 1 failed (`rust/red-narrow.log`) | 89 passed (`rust/green-3.log`, `green-3-pinned.log`) |
| Ustawienia oznaczają narzędzie nieoferowane | 88 passed, 2 failed (`rust/red-offered.log`) | 91 passed (`rust/green-4.log`, `green-4-pinned.log`) |
| Tylko read i operate dla aplikacji | 90 passed, 3 failed (`rust/red-grantable.log`) | 93 passed (`rust/green-5.log`, `green-5-pinned.log`) |
| Narzędzia widżetów | 91 passed, 5 failed i 20 ostrzeżeń „never used” (`rust/red-widgets.log`) | 96 passed (`rust/green-6.log`, `green-6-checks.log`) |

Stan końcowy Rust: `cargo fmt --check` czysto, `cargo clippy --all-targets -- -D warnings` czysto i 96 passed na 1.99.1 oraz na przypiętym 1.100.1.

Web, w kopii `web/` (`bun install --frozen-lockfile`):

| Krok | Czerwone | Zielone |
|---|---|---|
| `approvalState` (strona `/approve-agent`) | 2 failed, 38 passed (`web-red-model.log`) | 115 passed (`web-test-2.log`) |
| Kod użyty albo anulowany znika z kreatora | 1 failed, 48 passed (`web-red-used.log`) | 116 passed (`web-test-4.log`) |

Stan końcowy web: `vitest` 116 passed w 3 plikach; `tsc --noEmit` 32 błędy w drzewie, 0 w plikach `external-mcp` (`web-tsc-5.log`; pozostałe są w cudzych plikach: `sidebar.tsx`, `browser-ipc.test.ts`, `composer-views.test.tsx`, `project-settings-model.test.ts`, `project-settings.test.tsx`); `oxlint` 0 ostrzeżeń i 0 błędów na 13 plikach; `oxfmt --check` czysto.

Kolejność pracy, uczciwie: Rust, `approvalState` i stan użytego kodu powstały od testu. Model i widoki web powstały najpierw jako szkic, a testy doszły zaraz po nim; ich czerwonego przebiegu nie ma.

## Integracja z oknem 20 grudnia 2026

W katalogu Studio `/tmp/ade-t3-6517.S7fUck` plik `studio-nav21-access.log` dokumentuje trzy pierwsze testy na macOS ARM64, w tym ekran wprowadzania kodu, weryfikację OAuth i odwołanie dostępu. Czwarty test liczył wszystkie wpisy w indeksie. W dzienniku pojawiły się dwie wersje tej samej sesji. Po zmianie test sprawdza zbiór identyfikatorów oraz polecenie każdego rekordu sesji. Przeszedł trzy razy z rzędu w `studio-nav21-access-c.log`. Paczka miała SHA-256 `b0a762fe504062749fb53d2304cd553fc7693fb47a9049a1994e0717c8014765`.

Aplikacja zewnętrzna nie uzyskała dostępu do interfejsu urządzeń. Dla żądań terminala, danych klienta i poleceń sesji odpowiedź miała status 403 i kod forbidden. Dodanie odbiorcy ze ścieżką zakończyło się odmową, lista pozostała pusta. Po zapisaniu samego origin lokalny odbiorca potwierdził podpisane żądanie i otrzymał zdarzenie. W tym scenariuszu turę wykonuje agent testowy.

## Ograniczenia pierwotnej próby modułu

- **Build prawdziwego `ade-tauri`.** `external_mcp.rs` i `gate.rs` były sprawdzane typami tylko wobec atrap. W lokalnym drzewie nie ma jeszcze `client_access::pair`, `offers_as` ani `mod widgets;`, więc crate z moim modułem się dziś nie zbuduje.
- **E2E.** Cztery scenariusze nie były uruchomione. Zakładają: `<ExternalMcpSettings />` w Ustawieniach → „Sharing & access”; zarejestrowane polecenia i uprawnienia; kolumnę rodzajów dającą `agent` co najmniej `sidebar`, `session_records`, `search_sessions`, `prompt_status`, `projects`, `agents_on_path`, `send_prompt`, `session_action`; odrzucanie kodu `agent` przez `POST /client/v1/pair` i kodu urządzenia przez `Gate::redeem(…, "agent")`.
- **Prawdziwy `curl`.** Test jednostkowy sprawdza argumenty; samo wysłanie webhooka wykona dopiero scenariusz 4 E2E, na `127.0.0.1`.
- **Strumień kamieni milowych prawdziwego huba.** `gate.rs` czyta `Gate::follow(client, Follow::Sessions(∅), true)`; zachowanie sprawdza scenariusz 4.
- **Linki i polecenia aplikacji z kreatora.** Wzięte z wzorca, nieotwierane i nieuruchamiane.

## Ryzyka i rzeczy otwarte

- Ten sam token otwiera `/client/v1/call/*` wprost. Ogranicza go wyłącznie kolumna rodzajów i zakresy `client_access`; moja warstwa tego ruchu nie widzi.
- `authorize` nie wymaga uwierzytelnienia. Kto dosięga adresu, może zarejestrować klienta i zapełnić 16 miejsc czekających logowań, wypychając prawdziwe. Niczego to nie zatwierdza; właściciel widzi nazwy i adresy zwrotne.
- `agent_feedback`: `Diagnostics::feedback_tool` ma własne źródło i wspólny godzinny limit z resztą aplikacji. Aplikacja z operate może go wyczerpać.
- Klient sparowany przy `decision`, którego kodu autoryzacji nikt nie wymienił, znika dopiero przy następnym żądaniu do modułu. Do tego czasu jest na liście właściciela, a jego tokenu nie ma nikt.
- Narzędzia zmieniające projekty i widżety są ukryte, dopóki tabela nie da ich metod rodzajowi `agent`.
- Kształt kodu parowania (12 znaków z 32) jest powtórzony z prywatnego `client_access::secret`. `connect.html` mówi „five minutes” na stałe. Zmiana po stronie `client_access` wymaga zmiany tutaj.
- `tool_search` kończy listę na pierwszym wyniku, który przekroczyłby 8000 bajtów; `agent_widget_set` ma około 4870.
- Identyfikator logowania z samych cyfr (22 znaki base64url) router odczytałby jako liczbę i trasa pokazałaby „over”. Prawdopodobieństwo pomijalne.
- Decyzje dla integrującego: domyślny poziom w kreatorze (teraz „Read only”), czy montować `ExternalMcpNotice`, czy dodać więcej lokalnych aplikacji z poleceniami, wpisy tłumaczeń dla wiersza wyszukiwania i palety.
