# Dostawcy, modele, konta i limity w oknie Agenta

Zakres: Ustawienia → Dostawcy (T3-081…T3-091, T3-097), baner wyczerpanego limitu (T3-092), limity
dostawców (T3-094, T3-096) oraz zgodność adaptera Codex ze schematem `codex app-server`. Wiersze T3 pochodzą
z `t3-actions.md` (źródła T3 `3f4e5a218213c8885d9fe10f2c4478829385e5fc`). Bez T3 Connect, bez rejestru ACP
w sieci i bez generatorów tekstu (T3-093) — patrz „Otwarte”.

Zasady, których pilnuje kod, a nie interfejs:

- Okno nigdy nie uruchamia logowania samo. „Sign in” i „Sign out” otwierają terminal aplikacji z własnym
  poleceniem CLI dostawcy (`codex login`, `claude auth login`, `agy login`…). Argumenty zawierają tylko program,
  podpolecenie i ścieżkę katalogu konta, nigdy klucza, tokenu ani wartości zmiennej.
- Status logowania pochodzi z poleceń, które nie wypisują sekretów: `account/read` serwera Codex,
  `claude auth status --json`, `kiro-cli whoami --format json`, `fx status --json`. Wyjście jest parsowane do
  pól (metoda, e-mail, plan); surowy tekst trafia do diagnostyki dopiero po `ade_core::log::redact`.
- Modele pochodzą wyłącznie od agentów (`model/list` Codex, `fx models --json`, `kiro-cli chat --list-models`,
  opcje sesji ACP, `/model` sesji Agent CLI). W kodzie okna nie ma żadnej listy modeli.
- Zmienna o nazwie wyglądającej na sekret (`KEY`, `TOKEN`, `SECRET`, `PASSWORD`, `CREDENTIAL`, `AUTH`) przyjmuje
  tylko odwołanie `keychain:<usługa>` lub `op://…`; widok nigdy nie zwraca jej wartości.
- Przełączenie konta lub agenta po limicie nie poszerza uprawnień: `max_mode` sesji i `policy.json` zostają,
  tryb sesji jest ograniczany jak dotąd w `ipc/state.rs`.
- `policy.json` blokujące `providers` lub `agents` czyni odpowiednie zmiany odmową z nazwą pliku polityki.

## Kontrakt integracyjny (do wpięcia przez integratora)

Stan drzewa 20 grudnia 2026: integrator wpiął wszystko z tej sekcji (`main.rs`, `commands.rs`, uprawnienia,
rejestracja typów w `bindings.ts`, baner w `tab-content.tsx`). Lista zostaje jako kontrakt do sprawdzenia.

### `ade/tauri/src/main.rs`

```rust
mod providers;
// w łańcuchu Builder, obok pozostałych .manage(...):
.manage(providers::Probes::default())
```

### `ade/tauri/src/commands.rs` — wpisy makra `all!`

```rust
providers::providers_view,
providers::provider_status,
providers::provider_change,
providers::provider_auth_command,
providers::session_limits,
providers::session_failover,
providers::session_switch_account,
```

### `ade/tauri/capabilities/default.json` — `permissions`

```json
"allow-providers-view",
"allow-provider-status",
"allow-provider-change",
"allow-provider-auth-command",
"allow-session-limits",
"allow-session-failover",
"allow-session-switch-account"
```

### `ade/tauri/src/ipc.rs` — test `bindings_match_the_rust_types`

`.register::<crate::providers::ProvidersView>()`, `ProviderStatus`, `ProviderChange`, `TerminalCommand`,
`AuthAction`, `SessionLimits`, `FailoverOutcome` (wszystkie z `crate::providers`). Po każdej zmianie typów Rust
(ostatnio `Resend.actions`, `Resend.draft`, `FailoverOutcome.confirm`) `UPDATE_BINDINGS=1 cargo test -p ade-tauri
--locked` w `ade/`, potem oxfmt na `bindings.ts`. Typy TS strony są w `ade/web/src/providers.ts` i mają te same pola.

### `ade/web/src/index.css`

Bez zmian. Strona i baner używają tylko komponentów, których style `index.css` już importuje (alert, badge,
button, dialog, input, segmented-control, select, switch, textarea); paski limitów są własne, bez `progress`
i `tooltip`.

### Punkty montażu w interfejsie

| Miejsce | Wpięcie |
|---|---|
| `settings-page.tsx` | strona „Providers” w `titles` (np. przed „MCP servers”) i `{page === "Providers" && <ProvidersPage session={…} />}` z `./providers-page`. `session` to id sesji czatu (opcjonalny): dla sesji Agent CLI strona pokazuje konta i modele z CLI przez istniejące `session_action`. |
| widok wątku nad kompozytorem | `<UsageLimitBanner session={id} running={working} revision={…} />` z `./provider-limits` (plik `ade/web/src/provider-limits.tsx`; `usage-limits.tsx` należy do agenta Usage). `revision` ma się zmieniać, gdy przychodzi rekord `limits` albo kończy się tura (np. `seq` ostatniego takiego rekordu); komponent sam odpyta `session_limits`. Wpięte w `tab-content.tsx` (leniwie, tylko dla sesji spoza `agent serve`, której konta przełącza sam CLI). Pod banerem komponent pokazuje też panel „Stopped prompt” (PRV-20). |
| wybór agenta w kompozytorze | `providerAgents(view)` z `./providers` zwraca włączone, zainstalowane i własne agenty ACP (`{ name, command }`, ten sam kształt co `agents_on_path`), więc można nim zastąpić lub przefiltrować `agentsOnPath()`. |
| terminal logowania | `ProviderAuthTerminal` (z `./provider-auth-terminal`) używa `openTerminal` z `ipc.ts` z identyfikatorami PTY od `0x7000_0000`, poza zakresem `terminal-view.tsx`. Nic nie trzeba wpinać. |

### Klucz ustawień `providers` (tylko `~/.agents/app/settings.json` urządzenia)

```json
{
  "providers": {
    "disabled": ["gemini"],
    "custom": [{ "name": "Devin", "command": ["dsh", "--profile", "work", "acp"] }],
    "failover": { "mode": "ask", "when_all_limited": "wait", "resume": false, "fallback": "custom:Devin" }
  }
}
```

`fallback` to id dostawcy z tej strony (`codex`, `claudeAgent`, `custom:<nazwa>`…); zmiana przez
`provider_change` przyjmuje tylko dostawcę z listy. Konta zostają tam, gdzie zapisuje je już gpui ADE: `agents.<Agent>.accounts` (kolejność = kolejność
przełączania) i `agents.<Agent>.account` (domyślne), katalogi `~/.agents/app/accounts/<Agent>/<konto>`.
`Settings` nie odrzuca nieznanych kluczy, więc `providers` nie zmienia ich odczytu. Warstwy projektu i `agent.json`
repozytorium nie mogą dodawać własnych poleceń ani polityki przełączania (repozytorium nie uruchomi cudzego
programu); `policy.json` z kluczem `providers` lub `agents` wygrywa i blokuje zapis.

### Komendy

| Komenda | Wejście | Wynik | Uwagi |
|---|---|---|---|
| `providers_view` | — | `ProvidersView` | szybka: katalog, `PATH`, ustawienia, blokady polityki; bez uruchamiania procesów |
| `provider_status` | `id`, `account`, `refresh`, `loadModels` | `ProviderStatus` | asynchroniczna; wersja, logowanie, modele, limity; pamięć podręczna 5 min, limity czasu na każdy krok; `loadModels` raz uruchamia agenta ACP, by odczytać modele z opcji sesji |
| `provider_change` | `change: ProviderChange` | `ProvidersView` | zamknięty zbiór zmian (`enable`, `add_account`, `remove_account`, `default_account`, `move_account`, `add_custom`, `remove_custom`, `failover`, `set_env`, `remove_env`) |
| `provider_auth_command` | `id`, `account`, `action` (`login`/`logout`), `method` | `TerminalCommand` | tworzy katalog konta (0700), zwraca argv do `term_open` |
| `session_limits` | `id` | `SessionLimits` | ostatni rekord `limits` sesji, konta agenta ze znanymi limitami, propozycja polityki |
| `session_failover` | `id`, `seq` | `FailoverOutcome` | wykonuje politykę dla rekordu limitu `seq` dokładnie raz (tryb `auto`), w trybie `ask` tylko zwraca propozycję; `resend` — zatrzymany prompt do wysłania od razu, `confirm` — tylko po jawnym potwierdzeniu (PRV-20) |
| `session_switch_account` | `id`, `account` | — | jak `switch_agent`, ale zmienia konto: odmowa w trakcie tury, zapis `handoff`, `agent_session` czyszczone |

## Oczekiwane zachowanie (zapisane przed implementacją)

Stany: `plan` — zapisane, `test` — pokryte napisanym testem (Rust, vitest/SSR lub E2E; uruchomienie na Studio,
patrz „Wyniki”), `kod` — zrobione bez osobnego testu, `otwarte` — brak.

| ID | Ścieżka | Oczekiwany wynik | Przypadek brzegowy | Stan |
|---|---|---|---|---|
| PRV-01 | Lista dostawców | Wszyscy dostawcy T3 (Codex, Claude, Grok Build, fx, OpenCode, Antigravity, Kiro, Muse Code, Pi, lokalne ACP), pozostali znani agenci ADE, Agent CLI (ACP i `agent serve`) oraz własne polecenia ACP. Każdy ma ścieżkę uruchomienia: adapter Codex, ACP, terminal, sesja Agent CLI. | Muse (`muse serve`) i Pi (`pi --mode rpc`) mają własne protokoły bez adaptera: lista mówi „runs in a terminal” i dlaczego, nigdy nie udaje wątku. | test |
| PRV-02 | Wykrycie instalacji | Zainstalowany ⇔ plik wykonywalny programu w katalogu `PATH` aplikacji; ścieżka widoczna (`~`). | `agent` z Cursor CLI zamiast Agent CLI: wersja nie zaczyna się od `agent ` → ostrzeżenie, nie „Ready”. | test |
| PRV-03 | Wersja | `--version` z limitem 15 s na polecenie (cała sonda 20 s), wersja wyłuskana z wyjścia. | Zawieszony program zabity po limicie, stan „Warning” z przyczyną; kod ≠ 0 → „Error” z pierwszą linią stderr po redakcji. | test |
| PRV-04 | Odświeżanie | Stan w pamięci podręcznej 5 min; „Refresh provider status” i `mod+r` wymuszają; widoczny czas sprawdzenia. | Dwa równoległe odświeżenia tego samego dostawcy i konta czekają na jedną sondę; „Load models” nie zadowala się wynikiem bez modeli. | test (czas), kod (jedna sonda) |
| PRV-05 | Logowanie Codex | `account/read` w `CODEX_HOME` konta: brak konta → „Not signed in” i „Sign in”; ChatGPT → e-mail i plan; klucz API → „API key”. | Bez sieci i bez logowania sonda kończy się poprawnie; limity czytane tylko dla konta ChatGPT. | test |
| PRV-06 | Logowanie Claude | `claude auth status --json` w `CLAUDE_CONFIG_DIR` konta. | `loggedIn: false` → niezalogowany; nieczytelne wyjście → „unknown”, nie błąd; e-mail nie trafia do kroków diagnostyki. | test |
| PRV-07 | Logowanie pozostałych | Kiro `whoami --format json`, fx `status --json`; reszta „unknown” z nazwą polecenia logowania. | Kiro `{"account":null}` z kodem 1 → niezalogowany. | test |
| PRV-08 | Sign in | Terminal aplikacji (xterm w oknie dialogowym) uruchamia `/usr/bin/env CODEX_HOME=<katalog> codex login` (Windows: PowerShell). | Argv bez sekretów; katalog konta 0700; nazwa konta walidowana; kliknięcie obok okna, utrata fokusu (przeglądarka OAuth) i Escape w terminalu nie zamykają logowania; zamknięcie kończy polecenie; odmowa zapisu/zmiany rozmiaru pokazana w wierszu stanu, bez pustego `catch`. | test (argv), kod (terminal) |
| PRV-09 | Sign out | Własne wylogowanie CLI (`codex logout`, `claude auth logout`, `agy logout`, `kiro-cli logout`). | Brak polecenia wylogowania → przycisk niedostępny z wyjaśnieniem. | test |
| PRV-10 | Dodanie konta | `agents.<Agent>.accounts` + katalog; tylko agenci z katalogiem konfiguracji (Codex, Claude Code i ich warianty terminalowe). | Pusta nazwa, `/`, `\`, wiodąca kropka, znaki sterujące, > 64 znaki, duplikat → odmowa; blokada polityki → odmowa z nazwą pliku. | test |
| PRV-11 | Usunięcie konta | Znika z listy i z domyślnego; katalog i poświadczenia zostają. | Sesje na tym koncie działają dalej. | test |
| PRV-12 | Domyślne i kolejność | Domyślne konto nowych sesji; kolejność listy = kolejność przełączania. | Przesunięcie poza zakres → odmowa. | test |
| PRV-13 | Zmiana konta sesji | Jak `switch_agent`: odmowa w trakcie tury, zapis `handoff` po pierwszym prompcie, następny prompt niesie historię. | Konto spoza listy → odmowa; sesja `agent serve` → kierowana do `/account` CLI; limit sprzed `handoff` nie jest przypisywany nowemu kontu. | test (UI, rekordy), kod (zapis) |
| PRV-14 | Konta Agent CLI | Konta i ich stan z `/account` żywej sesji Agent CLI; wybór przypina konto sesji. | Brak żywej sesji `agent serve` → opis; „Sign in” otwiera `agent acp --login` (panel `/login`), bez czytania `~/.agents/accounts.json`. | test |
| PRV-15 | Modele Codex | `model/list`: domyślny oznaczony, ukryte pominięte, poziomy rozumowania z domyślnym. | Stronicowanie `nextCursor`; błąd listy nie psuje stanu logowania. | test |
| PRV-16 | Modele innych | fx `models --json`, Kiro `chat --list-models` tylko po zalogowaniu; ACP — „Load models” raz uruchamia agenta i czyta opcje sesji. | Brak listy → pusta sekcja z wyjaśnieniem, nie błąd; ≥ 40 modeli — lista wirtualizowana. | test |
| PRV-17 | Modele Agent CLI | Z `/model` żywej sesji Agent CLI. | — | test |
| PRV-18 | Limity Codex | `account/rateLimits/read`: okna z procentem i resetem, kredyty. | Konto z kluczem API nie pokazuje pustych pasków; `used` może być `null` w typach TS → 0 %. | test |
| PRV-19 | Baner limitu | Ostatni rekord `limits` sesji z `reached`: konto, okno, czas resetu, „Switch to <konto>” (najpierw proponowane), „Switch to <agent>”, „Dismiss”. | Brak rekordu lub `reached: false` → brak banera; w trakcie tury przyciski wyłączone z wyjaśnieniem; Agent CLI — tylko informacja. | test |
| PRV-20 | Polityka `auto` i wznowienie | Po rekordzie `limits` z `reached` i bezczynnej sesji przełącza na następne konto (lub agenta zapasowego), zapisuje `handoff`. Z `resume` zatrzymany prompt idzie ponownie od razu tylko wtedy, gdy jego tura nie zrobiła niczego, co mogłoby się powtórzyć, i nie czeka nowy szkic; inaczej panel „Send the stopped prompt again?” z listą działań i jawnym „Send it again”. Wysłanie omija kompozytor: szkic zostaje. | Ten sam rekord (`seq`) nie przełącza drugi raz; tura anulowana lub zakończona inaczej niż błędem/`aborted` nie wraca; narzędzie każdego rodzaju poza `read`/`search`/`think` (także `fetch`, `other`, puste), zapis pliku, zadanie koordynatora → potwierdzenie; nieudane wysłanie → komunikat, bez ponowienia; magazyn szkicu spóźniony o chwilę z właśnie wysłanym promptem nie jest nowym szkicem; tytuły działań po `redact`; `max_mode` bez zmian. | test |
| PRV-21 | Wszystkie konta wyczerpane | `wait` pokazuje najwcześniejszy reset; `stop` nic nie robi; `fallback` przełącza agenta. | Konto ze znanym limitem do resetu jest pomijane; po resecie wraca do kolejki; zapasowy, którego nie da się uruchomić, zostawia czekanie. | test |
| PRV-22 | Błędy limitu Codex | `error` z `codexErrorInfo` `usageLimitExceeded` lub `*SpendLimitExceeded` (w tym nowy `gatewaySpendLimitExceeded`) oznacza limit jako osiągnięty z ostatnimi oknami. | `rateLimitExceeded` i `willRetry: true` nie oznaczają limitu. | test |
| PRV-23 | Polityka urządzenia | `policy.json` z `providers`/`agents` → strona tylko do odczytu z informacją. | Przełączenie po limicie nie wybiera agenta spoza listy i nie poszerza trybu. | test |
| PRV-24 | Własne ACP | Nazwa, program i dosłowne argumenty (wiersz po wierszu, bez powłoki); trafia do wyboru agenta. | Pusty program, NUL lub nowa linia → odmowa; nazwa kolidująca ze znanym agentem → odmowa; własne ACP nie ma sekcji zmiennych (jego środowisko to środowisko okna). | test |
| PRV-25 | Zmienne środowiska | Nazwy `[A-Za-z_][A-Za-z0-9_]*`; sekretne tylko jako odwołanie `keychain:`/`op://`. | Widok zwraca źródło i znacznik sekretu, nigdy wartości; wartość wyglądająca na klucz, token lub hasło URL pod dowolną nazwą → odmowa bez powtórzenia wartości. | test |
| PRV-26 | Modele lokalne | Ollama / LM Studio i inne presety należą do Agent CLI (`custom_providers`); strona kieruje do `/login` i ustawień CLI. | Okno nie powiela presetów CLI. | kod |
| PRV-27 | Diagnostyka | Kroki sondy (PATH, wersja, logowanie, modele, limity) z wynikiem; „Copy diagnostics” kopiuje tekst po redakcji. | Ścieżka katalogu domowego skracana do `~`; nazwy zmiennych nie trafiają do tekstu. | test |
| PRV-28 | Wyłączenie dostawcy | Znika z wyboru agentów, status „Disabled”, sondy pomijane. | Wyłączenie nie zatrzymuje trwającej tury. | test |
| PRV-29 | Układ | Dwie kolumny od 48rem (lista 17rem + szczegóły), jedna poniżej; geometria jak T3 (wiersze `min-h-12`, `px-3 sm:px-4`, karty grup z linią podziału). | Długa lista (≥ 40) wirtualizowana. | kod (ocena wizualna na Studio) |
| PRV-30 | Klawiatura i dostępność | Strzałki i Home/End w liście, `mod+r` odświeża; przełączniki nazwane „Enable <dostawca>”; stan także tekstem, nie tylko kropką. | Fokus widoczny; ograniczony ruch respektowany przez komponenty biblioteki; panel PRV-20 sprawdzany axe w E2E. | test |
| PRV-31 | E2E | `e2e/providers.e2e.ts`: skryptowane agenty ACP (Node), tymczasowy HOME, bez sieci i logowań — cztery scenariusze PRV-20. | Lista/odświeżenie/terminal logowania z fałszywym `codex`/`claude` na `PATH` — nie napisane. | test (PRV-20), otwarte (reszta) |
| CDX-01 | Schemat Codex | Test porównuje schemat zainstalowanego Codex z zapisanym w izolowanym HOME/CODEX_HOME i przy różnicy wypisuje różnice semantyczne. | Brak `codex` na `PATH` → test nic nie porównuje (jak dotąd). | test |

## Wznowienie po limicie bez powtórzonych skutków (PRV-20)

Reguła w Rust (`ade/tauri/src/providers/failover.rs`), nie w interfejsie:

1. `unanswered` bierze ostatni prompt sesji (rekordy po `event::retire`, więc cofnięte przewinięciem odpadają).
   Wraca tylko, gdy po nim nie ma końca tury albo koniec ma `stop_reason` `error` lub `aborted` (`STOPPED`).
   Tura anulowana przez użytkownika, `refusal`, `max_tokens`, `max_turn_requests`, `end_turn` — nigdy.
2. `action` nazywa każdy skutek tej tury, który drugi przebieg może powtórzyć: wywołanie narzędzia każdego rodzaju
   poza `read`, `search`, `think` i wywołaniem subagenta (jego własne wywołania liczą się osobno), więc także
   `execute`, `edit`, `delete`, `move`, `fetch`, `other`, `switch_mode` i rodzaj pusty; `Wrote` (zapis pliku);
   `Task` i `Dispatched` koordynatora. Tytuł po `ade_core::log::redact`, pierwsza niepusta linia, bez duplikatów.
3. `resume` decyduje: bez działań i bez nowego szkicu → `FailoverOutcome.resend` (okno wysyła od razu); w każdym
   innym razie → `FailoverOutcome.confirm` (tylko po kliknięciu „Send it again”). Nowy szkic to tekst lub plik
   w szkicu sesji inny niż sam zatrzymany prompt: magazyn zapisuje kompozytor do 120 ms po edycji, więc tuż po
   wysłaniu może jeszcze trzymać ten prompt.
4. `first_time` przepuszcza jeden przebieg na rekord `limits` (`seq`), także przy dwóch oknach tej samej sesji;
   błąd przełączenia nie jest ponawiany.

W oknie (`ade/web/src/provider-limits.tsx`): `sendOnce` woła `sendPrompt` raz; odmowa trafia do panelu „The stopped
prompt was not sent again” z powodem i zdaniem „It is not retried, so nothing runs twice, and your draft stays as it
is.”, bez przycisku ponowienia (zostają „Copy prompt” do schowka i „Close”). Pusty `.catch(() => {})` zniknął także
z terminala logowania. Ponowne kliknięcie tego samego potwierdzenia nic nie robi (`sent`), a tura, która zaczyna
się w czasie pytania (użytkownik wysłał coś innego), zamyka pytanie bez wysyłania.

Dlaczego wznowienie nie czyści szkicu (ścieżki kodu, stan drzewa 20.12.2026):

- `send_prompt` (`ade/tauri/src/ipc.rs`, `pub async fn send_prompt`) nie zapisuje `meta.draft` ani
  `draft_attachments`; szkic sesji zmieniają tylko `save_draft` (z kontrolą `previous`), `rewind_session` →
  `restore_prompt` (`ade/tauri/src/thread.rs`) i start ze szkicu innej sesji (`ipc.rs`, `meta.draft = from.draft`).
- Tekst kompozytora żyje w `PromptInput` (`@rokartur/ui`): czyści go tylko własne wysłanie użytkownika, a odrzucenie
  dokleja odrzucony prompt przed bieżącym tekstem (`restore`); `MidTurn` czyści tylko po własnym „Queue”/„Steer”.
  Kompozytor montuje się od nowa (`key={reset}` w `tab-content.tsx`) wyłącznie po potwierdzonym przewinięciu.
- Baner nie woła `editPrompt`, `saveDraft` ani niczego z kompozytora; kopia promptu idzie tylko do schowka.

Testy tego zachowania: Rust `the_prompt_a_limit_stopped_is_sent_again_and_an_answered_or_cancelled_one_is_not`,
`a_turn_that_only_looked_is_sent_again_and_one_that_acted_lists_what_it_did`, `an_action_never_shows_a_key_or_a_password`,
`the_window_resends_by_itself_only_a_prompt_whose_turn_did_nothing_and_with_no_new_draft`,
`a_failover_acts_once_on_each_limits_record`, `a_limit_from_before_a_handoff_is_not_the_new_accounts`; vitest
`providers.test.ts` (teksty `outcomeText`, `confirmLines`, `listedActions`, `promptLine`, `resendFailed`); SSR
`provider-detail.test.tsx` („the stopped prompt”: lista działań, powód, przyciski, alert bez ponowienia); E2E
`e2e/providers.e2e.ts` z agentami z `e2e/providers-agent.ts`:

| Scenariusz | Dowód |
|---|---|
| tura z `execute` + nowy szkic | panel z „Run make” i powodem szkicu, axe bez poważnych naruszeń; przez 1 s zapasowy agent nie dostał nic; kompozytor i zapisany szkic = „my new draft”; po „Send it again” zapasowy dostaje „build it” raz, rekordy mają dwa prompty, szkic bez zmian, pierwszy agent dostał prompt raz |
| tura tylko z `read`, bez szkicu | zapasowy dostaje prompt sam, raz (także po 1 s), bez panelu |
| „Don't send” | nic nie idzie; szkic zostaje i to on idzie jako następny prompt |
| zapasowy agent nie startuje | panel-alert z powodem i „It is not retried…”; po 1,5 s agent uruchomiony dokładnie raz, w rekordach jeden prompt, szkic „keep me” zostaje |

## Codex: niezgodność schematu `the_installed_codex_prints_the_committed_schema`

Odtworzenie przed zmianą (20 grudnia 2026, `codex-cli 0.179.0`, zapisany schemat z `0.177.0`):
`cargo test -p ade-core --lib --locked agents::codex` → 29 passed, **1 failed**
(`the_installed_codex_prints_the_committed_schema`), 4 ignored.

Schemat wygenerowany z fałszywym `HOME`/`CODEX_HOME` i zablokowaną siecią (`sandbox-exec (deny network*)`) jest
bajtowo identyczny ze schematem z prawdziwym `HOME`: wynik nie zależy od konfiguracji użytkownika ani sieci.
Z prawdziwym `HOME` Codex przy okazji zapisuje aliasy `PATH` w `~/.codex`, dlatego test ma działać w izolacji.

Różnice semantyczne 0.177.0 → 0.179.0 (986 → 1016 definicji): 32 dodane, 2 usunięte (`v2/ThreadItemEntry`,
`v2/ThreadTurnsListTurn`), 20 zmienionych. Nowe żądania klienta: `accountSession/add`, `thread/images/read`;
zbiory metod `ServerRequest`, `ServerNotification`, `ClientNotification` bez zmian. Istotne dla adaptera:

| Zmiana | Wpływ na ADE |
|---|---|
| `ThreadStartParams`/`Response`: opcjonalne `isolatedDynamicTools`; `ThreadResumeResponse`: opcjonalne `itemsRevision` | Brak: pola opcjonalne, adapter ich nie wysyła ani nie wymaga. |
| `TurnStartParams` — tylko opisy | Brak. |
| `CommandExecutionRequestApprovalParams.approvalId`: ponowienie w sandboxie ma ten sam `itemId` i własny `approvalId` | Brak kolizji: odpowiedzi kluczowane id żądania JSON-RPC. |
| `CodexErrorInfo` + `gatewaySpendLimitExceeded` | Adapter dotąd nie czytał `codexErrorInfo`; PRV-22 dodaje rozpoznanie limitów (również nowej wartości). |
| `ConfigRequirements` + `workspaceAnnouncements`; `AccountSessions*` + `supportsChatgptAccountSwitching`, flagi przestrzeni roboczej, `AccountSessionsAdd*` | Brak w obecnym adapterze; konta ADE to osobne `CODEX_HOME`. |
| Usunięte `ThreadItemEntry`, `ThreadTurnsListTurn`, zmienione `thread/turns|items/*` | Adapter nie wywołuje tych metod. |

Plik schematu jest częścią zmiany: `ade/tests/codex-schema.json` w drzewie roboczym to wynik
`codex app-server generate-json-schema --experimental` z `codex-cli 0.179.0`, SHA-256
`895d72fb172077ddbc34df6d64b662844b59ca22e1e7440978e83d53958cbf5b`; w `HEAD` leży wersja 0.177.0
(`941e74d0b491f15df92624acdd2f6583d2ed6008d3061b5d82c9c79aed0358f3`). Kopia na Studio bez tego pliku daje
z 0.179.0 czerwony test — zgodnie z zamiarem, z listą zmian. Sprawdzenie, że Studio generuje ten sam plik:
`codex app-server generate-json-schema --experimental --out /tmp/ade-t3-6517-providers-studio-schema` i SHA-256
`codex_app_server_protocol.schemas.json` równe powyższemu. Inny skrót przy tej samej wersji oznacza inną kompilację
Codex; wtedy test wypisze zmienione metody i definicje do przeglądu, a plik trzeba wymienić dopiero po nim.

Zgodność w obie strony sprawdzona w izolowanej kopii `ade/core`: z schematem 0.179.0
`agents::codex` → 30 passed, 0 failed; z obecnym 0.177.0 adapter także przechodzi
`the_adapter_speaks_the_committed_codex_schema`. Wysyłane żądania są poprawne w obu wersjach.

## Wyniki

Uruchomione lokalnie przed poleceniem „wszystko tylko na Mac Studio” (20 grudnia 2026):

| Polecenie (w `ade/`) | Wynik |
|---|---|
| `cargo test -p ade-core --lib --locked agents::codex`, schemat 0.177.0, `codex-cli 0.179.0` | czerwony: 29 passed, 1 failed (`the_installed_codex_prints_the_committed_schema`), 4 ignored |
| to samo w izolowanej kopii `ade/core` ze schematem 0.179.0 | zielony: 30 passed, 0 failed |

Po tym poleceniu nic nie było uruchamiane lokalnie: ani `cargo`, ani `bun`, ani Playwright, ani żaden CLI dostawcy.
Kod jest formatowany ręcznie według `ade/rustfmt.toml` (200 kolumn) i `.oxfmtrc.json` (120 kolumn). Testy napisano
przed zmianą zachowania, ale ich przejście czerwone → zielone zobaczy dopiero Studio.

Napisane testy:

| Plik | Liczba | Zakres |
|---|---|---|
| `ade/tauri/src/providers/failover.rs` | 9 | propozycja konta, wszystkie konta wyczerpane, reset, jeden przebieg na rekord, limit sprzed `handoff`, PRV-20 (4) |
| `ade/tauri/src/providers/probe.rs` | 9 | wersja, logowanie Claude/Kiro/fx/Codex, modele, sekrety, pominięte sondy, limit czasu |
| `ade/tauri/src/providers/accounts.rs` | 5 | nazwy kont, kolejność i domyślne, własne ACP, zmienne i zapasowy, argv logowania |
| `ade/tauri/src/providers/config.rs` | 4 | odczyt częściami, źródło zmiennej bez wartości, `~`, nazwy sekretne |
| `ade/tauri/src/providers/catalog.rs` | 3 | katalog T3 i ADE, ścieżki uruchomienia, `PATH` |
| `ade/core/src/agents/codex.rs` | 6 nowych, 1 zmieniony | błąd limitu, sonda (4), nazwy zmian schematu; test schematu działa w izolowanym HOME |
| `ade/web/src/providers.test.ts` | 20 | teksty, klawiatura, konta i modele z CLI, diagnostyka, baner, PRV-20 |
| `ade/web/src/provider-detail.test.tsx` | 19 | szczegóły, lista, polityka, baner, panel zatrzymanego promptu (SSR) |
| `ade/web/e2e/providers.e2e.ts` | 4 | PRV-20 w prawdziwym oknie ze skryptowanymi agentami ACP |

Do uruchomienia na Studio (w kolejności; katalogi tymczasowe `/tmp/ade-t3-6517-providers-*`):

```sh
cd ade
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test -p ade-core --lib --locked agents::codex
cargo test -p ade-tauri --locked providers
cargo test -p ade-tauri --locked bindings   # przy różnicy: UPDATE_BINDINGS=1 …, potem oxfmt na bindings.ts
cd web
bun run typecheck && bun run lint && bun run fmt && bun run test
ADE_APP=<zbudowana aplikacja> bun run e2e e2e/providers.e2e.ts
# zgodność schematu Codex z wersją Studio
codex app-server generate-json-schema --experimental --out /tmp/ade-t3-6517-providers-studio-schema
shasum -a 256 /tmp/ade-t3-6517-providers-studio-schema/codex_app_server_protocol.schemas.json
# oczekiwane 895d72fb172077ddbc34df6d64b662844b59ca22e1e7440978e83d53958cbf5b dla codex-cli 0.179.0
```

### Schemat 0.179.0 → 0.180.0 (23 grudnia 2026)

`ade/tests/codex-schema.json` to teraz wynik `codex app-server generate-json-schema --experimental` z
`codex-cli 0.180.0` na Studio w pustym `HOME`, SHA-256
`361f85af12e3e9bc0f4246f1cc59ce05f2fad11f6b37f0c232eeb77f485ca4a0`. Przejrzane różnice, wszystkie bez
zmiany adaptera:

- Nowa metoda klienta `account/organizationMessages/dismiss` z dwoma typami i pole `gateway` w odpowiedzi
  `GetWorkspaceMessagesResponse`: ADE nie pokazuje wiadomości organizacji i metody nie wysyła.
- Nowe pola opcjonalne w żądaniach: `ConfigReadParams.excludeOrigins`, `ExperimentalFeatureListParams.compact`
  i `names`, `FeedbackUploadParams.modelRequestShare`, `TurnToolOutput.kind`. Pominięte zachowują działanie 0.179.0.
- Nowe pola w odpowiedziach: `fileEnvironment` w wiadomości agenta, `kind` i `isSteer` w `functionCallOutput`,
  `states` listy funkcji (tylko gdy klient prosi o `compact`), `OtelRequirements.resource_attributes`. Adapter
  czyta pola po nazwie, więc nieznane pomija.
- `daybreakProgramPropagationEnrolled`: zmienił się tylko opis.

## Otwarte

- T3 Connect, rejestr ACP pobierany z sieci i generatory tekstu (T3-093): poza zakresem z założenia.
- Strona zużycia należy do agenta Usage (`usage-*`); tu tylko limity dostawcy na stronie i baner sesji.
- Instalacja i aktualizacja CLI dostawców (zarządzane środowiska T3): okno tylko wykrywa program i podaje polecenie
  instalacji.
- `claude auth status --json`: pola czytane ostrożnie; inny kształt w nowszej wersji daje „unknown”, nie błąd.
- „Load models” agenta ACP: po 20 s okno przestaje czekać, ale porzucony start (`agents::models` →
  `acp::start` w trakcie `initialize`) nie zabija procesu, bo `Rpc` nie ma `Drop`, a `Agent` jeszcze nie powstał.
  Zawieszony agent może więc działać dalej do zamknięcia stdin. Poprawka należy do `ade-core` (poza moim zakresem).
- Po zmianie konta okno Tauri nie przenosi wybranego modelu i poziomu rozumowania na nowe konto (gpui ADE to robi);
  nowa sesja agenta startuje z jego domyślnymi.
- Własne polecenia ACP nie mają własnych zmiennych środowiska (dziedziczą środowisko okna).
- Sesja `agent acp` (bez `agent serve`) nie ma `session_action`, więc konta Agent CLI są tylko dla `agent serve`;
  baner limitu nie jest wpięty dla sesji `agent serve` (tam konta przełącza CLI) — decyzja integratora.
- PRV-20 jest zachowawcze: narzędzie rodzaju `fetch` lub `other` zawsze wymaga potwierdzenia; limit, który agent
  zgłosi tylko tekstem i turą `end_turn`, nie wraca do wysłania (wysyła się go ręcznie, kopia jest w panelu).
- PRV-20, wyścig: szkic wpisany w ciągu ~120 ms przed przebiegiem polityki może jeszcze nie być w magazynie i wtedy
  prompt idzie od razu. Szkic i tak zostaje w kompozytorze; zmienia się tylko kolejność.
- E2E listy dostawców, odświeżenia i terminala logowania z fałszywymi `codex`/`claude` na `PATH` (PRV-31) nie są
  napisane; ocena geometrii względem T3 (PRV-29) czeka na zrzuty ze Studio.
- Typy TS w `providers.ts` powtarzają wygenerowane `bindings.ts`; można je zastąpić importem po stabilizacji
  powiązań.
- Katalogi domowe E2E mają przedrostek `ade-t3-e2e-` z `e2e/app.ts` (wspólny plik, nie mój), nie
  `ade-t3-6517-providers-`.
