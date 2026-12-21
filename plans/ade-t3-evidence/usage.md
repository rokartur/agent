# Usage (zużycie i limity)

Wzorzec: [UsagePage w T3 Code 6517](https://github.com/pingdotgg/t3code/blob/3f4e5a218213c8885d9fe10f2c4478829385e5fc/apps/web/src/components/usage/UsagePage.tsx) i jego [kontrakt](https://github.com/pingdotgg/t3code/blob/3f4e5a218213c8885d9fe10f2c4478829385e5fc/packages/contracts/src/usage.ts). Dane pochodzą wyłącznie z plików na dysku użytkownika. Nie ma sieci, kluczy ani tokenów, a niczego nie wymyślono: koszt i liczby bez źródła są oznaczone jako nieznane.

## Dodatkowe rejestracje (potrzebne dla zgód na agentów zewnętrznych)

Stan: nowe polecenia i typy są w `ade/tauri/src/usage.rs` i `ade/tauri/src/usage/*`. Rejestracja starego API (`usage_summary`, `usage_limits`, typy, uprawnienia, przycisk i trasa) jest już w głównym checkoucie. Poniższe kroki dotyczą **tylko nowych rzeczy**. Bez nich `typecheck` strony nie przejdzie. Pliki spoza mojego zakresu nie zostały zmienione. Te same kroki zastosowałem w prywatnej kopii (`usage-external`) skryptem `usage-external-lab-registrations.py` i tam wszystko przechodzi.

1. `ade/tauri/src/commands.rs`, obok `usage::usage_summary` i `usage::usage_limits`: `usage::usage_access`, `usage::usage_access_set`.
2. `ade/tauri/capabilities/default.json`: `allow-usage-access`, `allow-usage-access-set` (test `only_local_workspace_windows_can_call_the_registered_commands` pilnuje zgodności obu list).
3. `ade/tauri/src/ipc.rs` (generator `bindings.ts`), obok istniejących `register`: `.register::<crate::usage::UsageAccess>()` i `.register::<crate::usage::UsageAccessInput>()`.
4. Regeneracja: `UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked bindings`, potem to samo bez zmiennej. Wygenerowane nazwy, których używa strona: `UsageAccess_Serialize`, `UsageSource_Serialize`, `UsageSummary_Serialize`. `UsageLimits` jest unią `UsageLimits_Serialize | UsageLimits_Deserialize` i działa jako zwykły `UsageLimits`.

Zmiany typów już zarejestrowanych (też wymagają regeneracji `bindings.ts`): `UsageStatus` ma nowy wariant `off`, `UsageOrigin` wariant `outside`, `UsageLimits` pola `local` i `sources`, a `Journal` (wewnętrzny) pole `origin`.

## Kontrakt dla właściciela okablowania

Moduł Rust: `ade/tauri/src/usage.rs`. Strona: `ade/web/src/usage-page.tsx`.

### Komendy Tauri

| Komenda | Argumenty | Wynik | Uprawnienie (`capabilities/default.json`) |
|---|---|---|---|
| `usage_summary` | `input: UsageSummaryInput` | `Result<UsageSummary, String>` | `allow-usage-summary` |
| `usage_limits` | brak | `Result<UsageLimits, String>` | `allow-usage-limits` |

Obie są `async` i czytają pliki w `spawn_blocking`. Pierwsza używa `State<Mutex<Store>>` tylko do zrzutu indeksu sesji i katalogu `store.root`, a blokadę zwalnia przed odczytem plików. Dopisz `usage::usage_summary` i `usage::usage_limits` do `commands::all!`.

### Typy do `register::<...>()` w generatorze `bindings.ts`

`crate::usage::UsageSummaryInput`, `UsageSummary`, `UsageBucket`, `UsageTokens`, `UsageSessionRow`, `UsageSource`, `UsagePricing`, `UsageLimits`, `UsageLimitGroup`, `UsageLimitWindow`, `UsageAccountRow`. Wszystkie pola są w `snake_case`, a `u64` generator zamienia na `number` (wartości mieszczą się w 2^53). Dwie rzeczy, które generator robi i na które `usage-ipc.ts` i `usage-model.ts` są już przygotowane:

- Typy z polami `Option` dostają warianty `_Serialize` i `_Deserialize`. Dla usage są to `UsageSource`, `UsagePricing` i `UsageSummary`, więc TS importuje `UsageSummary_Serialize as UsageSummary` i `UsageSource_Serialize as UsageSource`. Pozostałe typy mają zwykłe nazwy.
- `f64` generuje się jako `number | null` (NaN i nieskończoność nie przechodzą przez JSON). Model w TS czyta `cost_usd ?? 0` i `used ?? 0`, więc `null` nigdy nie staje się zerem kosztu, bo koszt nieznany jest osobnym polem (`unpriced_*`).

Po dodaniu `register::<...>()` uruchom `UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked bindings`, a potem ten sam test bez zmiennej. Strona kompiluje się dopiero z wygenerowanymi typami.

### Wejście `UsageSummaryInput`

`{ edges: number[] }`. To granice kubełków w milisekundach epoki, rosnące, od 2 do 1001 wartości, rozpiętość najwyżej 400 dni. Kubełek `i` obejmuje `[edges[i], edges[i+1])`. Okno liczy przeglądarka przez `Intl` w strefie użytkownika, więc DST, 23- i 25-godzinne doby oraz strefy z przesunięciem 30 lub 45 minut są poprawne bez bazy stref po stronie Rust. Zły argument zwraca błąd tekstowy i nic nie czyta.

### Wyjście `UsageSummary`

| Pole | Znaczenie |
|---|---|
| `read_at` | Czas odczytu (ms). |
| `since`, `until` | Pierwszy i ostatni brzeg okna (ms). |
| `buckets: UsageBucket[]` | Jeden wiersz na `(index, provider, model)`: `tokens`, `cost_usd` (tylko znany), `cache_savings_usd`, `records`, `reported_records` (koszt z pola `billed`), `priced_records` (z katalogu cen), `unpriced_records`, `unpriced_tokens`, `sessions`. |
| `sessions: UsageSessionRow[]` | Najwyżej 500 sesji według tokenów: `id` (identyfikator sesji ADE, pusty gdy sesja nie jest otwarta w Agencie), `cli_session`, `title`, `project`, `providers`, `tokens`, `cost_usd`, `unpriced_records`, `records`, `first_at`, `last_at`, `origin` (`agent_cli` lub `ade`), `subagents`. |
| `sessions_total` | Liczba sesji z aktywnością, także ponad limit wierszy. |
| `sources: UsageSource[]` | Stan każdego źródła: `kind` (`agent_cli`, `ade_sessions`), `status` (`ok`, `missing`, `partial`, `failed`), `scanned_files`, `skipped_files`, `malformed_records`, `duplicate_records`, `distinct_sessions`, `message`. |
| `pricing` | `status` (`cached`, `unavailable`), `fetched_at`, `known_models`. Katalog to `~/.agents/cache/models.json` z CLI. |
| `scan_ms` | Czas odczytu. |

### Wyjście `UsageLimits`

`{ read_at, groups: UsageLimitGroup[], accounts: UsageAccountRow[] }`.

- `groups`: ostatnio zgłoszone przez agenta okna z zapisów `Limits` sesji ADE z ostatnich 7 dni, najwyżej jedna grupa na agenta (`provider`): `session`, `title`, `observed_at` (ms), `windows` (`window`, `used` w procentach, `resets_at` w sekundach, 0 gdy nieznane), `credits`, `reached`. To ostatnia obserwacja, nie odczyt na żywo. Okno po `resets_at` pokazuje przeglądarka jako nieaktualne.
- `accounts`: zużycie lokalne kont z dzienników CLI względem okien 5 h i 7 d liczonych od teraz: `provider`, `account` (zamaskowane `…abcd`), `requests_5h`, `requests_7d`, `tokens_5h`, `tokens_7d`, `first_at`, `last_at`. CLI nie zapisuje procentów limitów subskrypcji na dysku, więc strona nie podaje ich dla konta i wprost to pokazuje.

### Powierzchnia UI dla okablowania

- `UsagePage` w `ade/web/src/usage-page.tsx`, właściwości `{ close: () => void; openSession: (id: string) => void }`. `openSession` dostaje identyfikator sesji ADE z `UsageSessionRow.id`. Strona wywołuje je tylko dla niepustego.
- Strona renderuje `<section role="region" aria-label="Usage">` i zajmuje cały obszar roboczy. Przycisk w stopce o nazwie dostępnej `Usage` ma ją otwierać, a `close` przywraca poprzedni widok i fokus.
- Style: `ade/web/src/usage-page.css` jest importowany przez `usage-page.tsx`, więc `index.css` nie wymaga zmian dla tego pliku. Komponenty `@rokartur/ui`, których używa strona, to `alert`, `badge`, `button`, `checkbox`, `dialog`, `empty-state`, `input`, `popover`, `segmented-control`, `select`, `skeleton`, `split-bar`. Wszystkie mają już linię `@import "@rokartur/ui/sources/<id>.css"` w `src/index.css`.
- Stan ładowania i błędy idą przez TanStack Query: klucz `["usage", strefa, dni, początek, koniec]` i `["usage-limits"]`. `QueryClientProvider` jest już w `main.tsx`.
- Preferencje urządzenia (metryka, okno, ukryci dostawcy, ceny własne) trafiają do `localStorage` pod `ade:usage:v1` i `ade:usage-prices:v1`. Ustawienia hosta ani projektu nie są dotykane.

## Oczekiwane zachowanie i przypadki brzegowe

| ID | Oczekiwany rezultat | Przypadek brzegowy |
|---|---|---|
| USG-01 | Suma tokenów i kosztu w oknie równa się sumie wpisów `usage` z dzienników CLI w tym oknie. Granica dolna jest włączona, górna wyłączona. | Wpis dokładnie na górnej granicy, przed oknem i z `timestamp` 0 nie liczy się, ten ostatni raportuje się jako pominięty. |
| USG-02 | Koszt bierze `billed`, a bez niego cenę z katalogu CLI z progami długiego promptu i zapisem cache 1 h za podwójną cenę wejścia. Rekord bez żadnej ceny zostaje w tokenach i w `unpriced_*`. | Nieznana cena nigdy nie pokazuje się jako 0 USD: wiersz modelu mówi „Unpriced”, a podsumowanie podaje udział. Brak katalogu daje `pricing.status = unavailable` i działa dalej. |
| USG-03 | Skopiowana sesja (`/clone`, fork przy drugim procesie) nie liczy tej samej odpowiedzi dwa razy. Rekord o tym samym `id` liczy się raz, w najstarszej sesji. | Wpis bez `id` liczy się zawsze. Ten sam `id` w jednym pliku też raz. |
| USG-04 | Zapis w toku (ostatnia linia bez nowej linii) i uszkodzona linia nie przerywają odczytu. Uszkodzone linie są policzone w `malformed_records`, źródło dostaje `partial` z komunikatem. | Bajty spoza UTF-8 nie przerywają pliku. Nieznane typy wpisów i pola zostają zignorowane. |
| USG-05 | Brak katalogu sesji to `missing` bez błędu. Nieczytelny plik zwiększa `skipped_files` i nie ukrywa reszty. | Katalog bez uprawnień do odczytu daje `failed` z komunikatem, co zachowano i jak ponowić. |
| USG-06 | Sesje podagentów wchodzą do wiersza sesji nadrzędnej (`subagents`). Gdy rodzica nie ma, wiersz jest własny. | Podagent, którego rodzic leży poza oknem, nadal liczy się w tokenach okna. |
| USG-07 | Sesje agentów ACP i Codex bez dziennika CLI dają tokeny z `TurnEnd` i koszt z przyrostów skumulowanego `Usage`. Sesje ADE powiązane z dziennikiem CLI przez `agent_session` nie liczą się drugi raz. | Spadek skumulowanego kosztu (nowy proces) liczy nową wartość jako przyrost. Cofnięte rekordy (`Rewind`) nie liczą się. |
| USG-08 | Limity pokazują ostatnie okna zgłoszone przez agenta z czasem obserwacji. Po `resets_at` okno jest oznaczone jako nieaktualne. | Brak jakiejkolwiek obserwacji pokazuje stan „No limits reported” z wyjaśnieniem, skąd agent je bierze. |
| USG-09 | Konta CLI pokazują tylko zamaskowany koniec identyfikatora i liczby żądań w oknach 5 h i 7 d. | Pełny identyfikator konta nie opuszcza Rust. Treść wiadomości, klucze i `cwd` poza polem `project` sesji też nie. |
| USG-10 | Strona zachowuje metrykę, okno i ukrytych dostawców po restarcie. Zmiana okna nie czyści widocznych danych, a pokazuje stan ładowania. | Uszkodzone `localStorage` wraca do wartości domyślnych. |
| USG-11 | Odświeżenie błędu zachowuje ostatnie dane i mówi, co się stało, co zachowano i jak ponowić. | Dwa szybkie odświeżenia dają jedno zapytanie. Zmiana okna w trakcie odczytu nie nadpisuje nowszego wyniku starszym. |
| USG-12 | Klawiatura: `1`, `2`, `3` metryka (koszt, tokeny, limity), `[` i `]` okno, `r` odświeża, Esc zamyka. Skróty nie działają w polach tekstowych ani przy otwartym oknie dialogowym. | IME (`isComposing`) nie uruchamia skrótów. |
| USG-13 | Wąskie okno przełącza pasek wyboru okna i metryki na listy rozwijane, a tabela przewija się w poziomie w obszarze z fokusem. | Długie nazwy modeli i projektów nie wypychają przycisków. |
| USG-14 | Jasny i ciemny motyw używają tokenów biblioteki. Wykres ma tabelę dla czytników ekranu, a `prefers-reduced-motion` wyłącza animacje. | Kolor nie jest jedynym nośnikiem informacji. |
| USG-15 | Ceny własne dla niewycenionych modeli są lokalne dla urządzenia, widoczne jako „Custom price” i można je usunąć. Liczą tylko rekordy bez kosztu. | Ujemna, nieskończona i pusta cena jest odrzucana w formularzu. |

## Zgoda na agentów zewnętrznych (USG-16..21)

Zakres: strona nie czyta niczego spoza Agenta, dopóki użytkownik nie zgodzi się osobno na każdego agenta. Wzorzec to karta „Show agent usage?” z T3 Nightly 6517 (zrzuty `/tmp/ade-t3-6517.S7fUck/reference-usage-*`).

| ID | Oczekiwany rezultat | Przypadek brzegowy |
|---|---|---|
| USG-16 | Dopóki agent (Claude Code, Codex) nie ma odpowiedzi, jego katalog historii nie jest otwierany: źródło ma `status = off` z komunikatem, a strona pokazuje kartę pytania zamiast treści. Brak odpowiedzi znaczy odmowa. | Katalog bez uprawnień do odczytu (`chmod 000`) przy braku zgody daje `off`, nie `failed`: nikt go nie próbował otworzyć. |
| USG-17 | „Allow” zapisuje odpowiedź na urządzeniu (`<store.root>/usage-access.json`, tryb 0600, zapis atomowy) i dołącza tokeny, koszt, sesje i limity tego agenta. Odpowiedź przeżywa restart. | Odwołanie („Usage access”, przełącznik) usuwa dane agenta z pamięci strony natychmiast (`resetQueries`) i z następnego odczytu. Ostatni wybór wygrywa. |
| USG-18 | Z Rust wychodzą wyłącznie agregaty. Treść wiadomości, ścieżki, tokeny i klucze nie opuszczają procesu. Dane logowania agentów nie są czytane w ogóle (żadnego `.credentials.json`, `auth.json`, keychaina). | Test e2e i Rust wstawiają w historię sztuczny tekst „PRIVATE” i sprawdzają, że nie ma go w odpowiedzi poleceń. |
| USG-19 | Sesja uruchomiona w tym oknie i obecna w historii agenta liczy się raz (`journal_ids`) i zachowuje wiersz z identyfikatorem i tytułem sesji ADE. | Kopie i podagenty Codex (seria zapisów w <1 s od meta) i powtórzone sumy nie liczą się drugi raz (`duplicate_records`). |
| USG-20 | Limity Codex to ostatni zapis `rate_limits` (`used_percent`, `window_minutes`, `resets_at` lub `resets_in_seconds`), z czasem zgłoszenia. Etykiety okien to „5h” i „7d”. | Claude Code nie zapisuje procentów limitów, więc pokazuje się tylko „Used on this computer”, a strona mówi dlaczego. Nic nie jest wyliczane. |
| USG-21 | Katalogi historii biorą się ze zmiennych `CLAUDE_CONFIG_DIR` i `CODEX_HOME`, tylko gdy ścieżka jest bezwzględna. | Plik zgód z nowszą wersją (`version > 1`) jest „zablokowany”: nic nie pozwala, zapis jest odrzucony, plik nietknięty, a strona pokazuje komunikat zamiast pytać. Uszkodzony plik to brak odpowiedzi z komunikatem, a następna odpowiedź go zastępuje. |

Projekt: egzekwowanie jest w Rust. Skanery (`usage/claude.rs`, `usage/codex.rs`) dostają katalog tylko dla agenta, na którego użytkownik się zgodził, więc błąd w UI nie może otworzyć cudzej historii. Nieznane pola i agenci w pliku zgód są zachowywane. Przeglądarka pyta o każdego jeszcze nieodpowiedzianego agenta naraz (jak T3), a dialog „Usage access” (przycisk obok odświeżania) pozwala odwołać i zezwolić ponownie. `UsageAccessPanel` jest eksportowany z `usage-access.tsx`, gdyby właściciel Settings chciał go osadzić.

Liczenie: Claude Code `~/.claude/projects/**.jsonl` (klucz `claude:{message.id}:{requestId}`, maksimum każdego kanału z powtórzonych bloków, `<synthetic>` pominięte, `costUSD` jako `billed`, podagenci z katalogów `subagents` dostają rodzica); Codex `~/.codex/sessions/**/rollout-*.jsonl` (`token_count.last_token_usage` na zdarzenie, wejście bez cache = wejście − cache − zapis cache, model z `turn_context`, powtórzone sumy i znaczniki o zerowych składnikach pominięte). Chodzenie po katalogach nie podąża za dowiązaniami, ma ograniczoną głębokość, zostawia niedokończoną ostatnią linię i dekoduje bajty spoza UTF-8 z zamianą.

## Czerwone i zielone testy

**Rust.** Testy powstały przed implementacją skanerów. Uruchomienie przez właściciela okablowania na szkielecie (`studio-bind7f.log`): 328 zaliczonych, **23 niezaliczone, wszystkie w `usage::`** (9 w `claude`, 9 w `codex`, 5 integracyjnych: `another_agents_history_is_not_read_before_it_is_allowed`, `an_agent_that_is_not_allowed_has_its_folder_left_unopened`, `an_allowed_agents_history_adds_tokens_cost_and_sessions_and_a_revoked_one_leaves_at_once`, `a_session_run_in_this_window_is_counted_once_and_keeps_its_row_when_the_agent_history_has_it`, `limits_take_the_newest_report_of_codex_with_its_time_and_say_what_claude_cannot`). Testy `access.rs`, `files.rs` oraz `only_aggregates_leave_when_another_agents_history_is_read` i `the_folders_come_from_the_agents_own_variables_only_when_absolute` pisałem razem z implementacją, więc na szkielecie przechodzą. Dla `access.rs` zrobiłem testy mutacyjne.

Po implementacji (`usage-external-green1.log`): `cargo test -p ade-tauri --locked usage::` → **55 zaliczonych, 0 niezaliczonych** (10 `access`, 9 `claude`, 10 `codex`, `files`, oraz testy `usage::tests`). Mutacje (`usage-external-mutation.log`): zamiana „tylko Allowed pozwala” na „wszystko poza Denied pozwala” daje **5 niezaliczonych** (`a_word_this_build_does_not_know_is_not_a_yes`, `nobody_is_asked_yet_and_so_nothing_is_allowed`, oraz 3 integracyjne). Usunięcie sprawdzenia `locked` w `allows` przeżywa: to mutant równoważny, bo plik zablokowany w ogóle nie jest interpretowany (wszyscy agenci są bez odpowiedzi), a `locked` zostaje jako druga linia obrony. Test `a_file_from_a_newer_agent_…` pilnuje obu skutków.

**TypeScript.** `usage-model.test.ts` na starym modelu: 42 testy, **10 niezaliczonych** (`usage-external-ts-red.log`). Z nowym modelem: **42 zaliczone** (`usage-external-ts-green.log`, ponownie po formatowaniu: `usage-external-ts-green2.log`).

## Wyniki po implementacji (wszystko uruchamiane na Studio, kopia `usage-external`)

| Bramka | Wynik |
|---|---|
| `cargo test -p ade-tauri --locked usage::` | 55 zaliczonych, 0 niezaliczonych |
| `UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked bindings`, potem bez zmiennej | 3 zaliczone w obu przebiegach (`usage-external-bind1.log`) |
| `cargo clippy -p ade-tauri --all-targets --locked -- -D warnings` | **0 błędów w `usage`**. Ostrzeżenie `method unanswered is never used` w `access.rs` (to, o które prosił właściciel okablowania) poprawione przez `#[cfg(test)]`. Zostają dwa błędy w plikach spoza mojego zakresu **w kopii prywatnej** (`browser.rs: unused import PickedBox`, `speech/pcm.rs: chunks_exact`), których w głównym checkoucie nie ma (`browser.rs` usunięty, mowa do sprawdzenia przez właściciela) |
| `rustfmt --edition 2024 --config-path rustfmt.toml --check` na `usage.rs` i `usage/*.rs` | zgodny |
| `bunx vitest run src/usage-model.test.ts` | 42 zaliczone |
| `bun run typecheck` | **0 błędów w plikach `usage*` i `e2e/usage*`**. W kopii prywatnej zostają błędy w `tool-settings-*` (brak ich typów w moim wygenerowanym `bindings.ts`, nie moje pliki) |
| `oxlint`, `oxfmt --check` na `src/usage*` i `e2e/usage*` | 0 ostrzeżeń, 0 błędów; zgodne |

**Czego nie uruchomiłem.** Pełna kompilacja wydania aplikacji i `playwright e2e/usage.e2e.ts` (22 testy: 13 dotychczasowych i 9 nowych) **nie zostały wykonane**. Zbudowałem frontend (`vite build`, 18 s), a kompilację Rust wydania rozpocząłem, ale na prośbę właściciela okablowania (Studio przeciążone, potrzebne ciche okno do pomiarów pamięci) zatrzymałem ją i nie wznawiałem. Nowe testy e2e są więc **napisane i sprawdzone typami, ale niewykonane**. Do uruchomienia: `ADE_APP=<zbudowana aplikacja> bunx playwright test e2e/usage.e2e.ts e2e/accessibility.e2e.ts e2e/navigation.e2e.ts`.

Baza dla dotychczasowych 13 testów: snapshot nav5, plik wykonywalny `nav5/dist/tauri/Agent.app/Contents/MacOS/ade-tauri`, SHA-256 `bae931fb41fabb28c63a263678851f891a51f9666e6d55d786c0f08ede2f83ce`. Log `studio-nav5-usage.log`: **17 zaliczonych**, z czego 13 to testy usage, a 4 to sąsiedzi (accessibility i 3 nawigacji). Ten log jest dla starego kodu bez zgód, więc nie dowodzi nowych testów.

Testy Rust pokrywają także stare przypadki: granice okna, `billed` kontra katalog z progami i cache 1 h, rekordy bez ceny, deduplikację kopii sesji, niedokończoną i uszkodzoną ostatnią linię, brak i nieczytelny katalog, podagentów, sesje ADE z `TurnEnd` i skumulowanym `Usage`, `Rewind`, limity, maskowanie kont, brak wycieku treści i pełnych ścieżek, limit 500 wierszy i walidację krawędzi.

Scenariusze e2e w `ade/web/e2e/usage.e2e.ts` (wszystkie na sztucznych danych w izolowanym HOME, także `CLAUDE_CONFIG_DIR` i `CODEX_HOME` w nim): trzynaście dotychczasowych (sumy, ceny własne, ukrywanie dostawcy, Limits, skróty `1/2/3` i `c/t/l`, otwarcie sesji, dialog modelu, wąskie okno, 620 sesji, nieczytelny katalog, pusty stan, kontrakt komend z czterema źródłami, axe) oraz dziewięć nowych: pytanie przed odczytem i nic nie otwarte; „Allow” przeżywa restart (Tokens 724K, Cost ≥ 3,50 USD); „Don’t allow”; odwołanie i ponowne zezwolenie z dialogu (747K ↔ 729K); Limits z Codex 25% i „Reported 2 h ago”, tabela lokalna i uwaga o Claude; nieudany zapis z „Try again”; plik z nowszą wersją zostaje nietknięty; kontrakt poleceń zgód; axe w obu motywach i kolejność Tab dla karty.

## Świadome różnice względem T3

- **Brak „Cost by type”.** T3 dzieli koszt na wejście, wyjście i cache. Dziennik CLI zapisuje jedną rozliczoną sumę na odpowiedź, więc podział byłby wymyślony. Zamiast tego jest „Cost by provider” i „Tokens by type”.
- **Domyślna metryka to Limits**, jak w T3. Procent okna pokazuje się tylko tam, gdzie agent go zapisał (Codex, Claude Code w sesji ADE), z czasem zgłoszenia. Żadnego procentu nie wyliczono.
- **Logowanie agentów nie jest czytane.** Karta T3 mówi „Session history and sign-in”. Nasza mówi „Session history. Its sign-in is never read.”. Dlatego Claude Code nie ma procentów limitów, a strona to wyjaśnia. Brak T3 Connect.
- **Skróty:** dodatkowo litery `c`/`t`/`l` obok `1`/`2`/`3`; `[` i `]` dla okna zostają; skrótów `mod+Shift+1..4` z T3 nie ma.
- **Rejestry Codex `token_usage_record` nie są czytane**; liczą się zdarzenia `token_count`.
- Po ukryciu dostawcy wiersze sesji pozostają całymi sesjami, a licznik sesji pokazuje „+”, gdy lista jest przycięta do 500.
- Cena własna dotyczy tylko rekordów bez ceny z jakiegokolwiek źródła i nigdy nie nadpisuje kwoty rozliczonej ani ceny z katalogu.
- Legenda wykresu wymienia wszystkich dostawców okna, także ukrytych, żeby kolor oznaczał tego samego dostawcę w każdym widoku.
- Limit Codex to ostatnia zapisana obserwacja, nie odczyt na żywo.

## Praca wizualna, która jeszcze została

Porównanie pikselowe z referencją T3 (`reference-usage-{compact,default,wide}-{light,dark}.png`) **nie zostało wykonane**: nagłówek (okruszki „Usage / All environments / All providers”, segmenty Cost/Tokens/Limits, odświeżanie, zamknięcie) i karta zgody (obramowana lista wierszy z przełącznikami, „Don’t allow” jako przycisk obrysowany i „Allow” jako główny) są odtworzone z opisu i zrzutów, ale bez nakładki różnicowej przy 420, 760 i 1200 px w obu motywach. Wymaga to uruchomionej aplikacji.

## Pozostałe bramki (po stronie właściciela okablowania)

1. Kroki z sekcji „Dodatkowe rejestracje” i dwa przebiegi regeneracji `bindings.ts`.
2. Pełne `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked` oraz `bun run lint`, `bun run fmt`, `bun test` w całym workspace.
3. `bun run e2e usage.e2e.ts` (oraz accessibility i navigation) z `ADE_APP` wskazującym nową zbudowaną aplikację. Kilka asercji zależy od CEF (`setViewportSize`, `chmod 000` jako ten sam użytkownik), więc pierwsze uruchomienie może wymagać drobnych poprawek selektorów.
4. Porównanie wizualne z T3 Nightly 6517, jasny i ciemny motyw, szerokości 420, 760 i 1200 px, oraz pakowanie.
