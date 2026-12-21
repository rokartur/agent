# Worktree i skrypty projektu — oczekiwania, brzegi, dowody

Obszar: wybór repozytorium, gałęzi bazowej/ref, prefiksu i trybu (lokalnie / nowy worktree / istniejący), kopiowanie
i submoduły, zgoda na konkretny skrypt repozytorium, uruchamianie, log, anulowanie, sprzątanie i odzyskiwanie.
**Nie obejmuje GIT-01** (błąd skryptu w rozmowie — integruje `ipc.rs` i UI rozmowy); ten dokument dostarcza dla niego
kontrakt: `Failure` z kodem wyjścia i ścieżką logu oraz zadanie, które nie dotyka szkicu.

Wzorzec: T3 Code `0.1.18-nightly.20261220.6517` (`3f4e5a21`) — `docs/user/{project-settings,t3-json,multi-repo-projects,thread-sidebar}.md`,
`apps/web/src/{projectScripts,worktreeLayoutApproval,worktreeRepositoryChoiceStore,worktreeCleanup}.ts`,
`components/BranchToolbar*.tsx`. Rejestr: [t3-actions.md](t3-actions.md) T3-024, T3-028, T3-047, T3-049, T3-064.
Istniejący rdzeń: `ade/core/src/workspace.rs` (create, approve, discard, merge) — nie zmieniam jego kontraktu
(`create`, `create_in_background`, `Progress`, `Creation`, komunikaty błędów), GPUI `ade/src` nadal go używa.

## Zasady (obowiązują każdy wiersz)

1. **Żadnej utraty danych użytkownika.** Usuwa się wyłącznie worktree z oznaczeniem Agenta (`adeStartFrom`), bez
   niezatwierdzonych plików i bez commitów, które nie są na ref startowym ani zdalnie. Worktree użytkownika
   (`Foreign`) jest tylko wymieniane. Każda lista „ryzyka” musi być pokazana i potwierdzona, zanim cokolwiek zniknie.
2. **Zgoda dotyczy dokładnego tekstu.** Zgoda = (repo, hash git-obiektu tekstu). Zmiana tekstu = nowa zgoda. Skrypt
   z `agent.json`/`t3.json` sklonowanego repo nigdy nie startuje sam.
3. **Egzekwowanie po stronie Rust.** Strona nie podaje ścieżek do usunięcia ani „zatwierdzonych” skryptów: komenda
   sprawdza, że ścieżka jest worktree tego repo, a tekst zgody równa się bieżącemu skryptowi.
4. **Wynik zawsze jednoznaczny:** każde zadanie kończy się dokładnie jednym `Done` (sukces / błąd / anulowano) i mówi,
   co zostało zachowane (worktree, gałąź, log) i jak kontynuować.
5. Log skryptu ma uprawnienia `0600`, jest ograniczony rozmiarem i zawiera tylko to, co skrypt wypisał (bez środowiska).

## Tabela scenariuszy

Stan: `test` = test automatyczny zapisany i zielony w izolacji; `do-integracji` = kod gotowy, wymaga wpięcia przez
główny wątek (nie uruchamiane tu); `otwarte` = nie zrobione. Wszystko, co dotyka okna, ma `do-integracji` do czasu
wpięcia i uruchomienia `ade/web/e2e/worktrees.e2e.ts` na zbudowanej aplikacji.

### A. Opcje, plan, walidacja (`workspace/plan.rs`)

| ID | Czynność → oczekiwany wynik | Brzeg | Źródło T3 | Test |
|---|---|---|---|---|
| WT-01 | `options(projekt)` zwraca repozytorium, listę ref (lokalne, zdalne, tagi) z oznaczeniem bieżącej i domyślnej, prefiks, tryb domyślny. Domyślna baza: ustawienie `worktree.startFrom` jeśli się rozwiązuje, inaczej bieżąca gałąź, inaczej `<remote>/HEAD`, inaczej pierwsza. | Odłączony HEAD → baza to skrót commita, `detached=true`; repo bez commitów → `blocked` z powodem, tylko tryb lokalny; katalog poza git → `blocked`, tylko lokalny; podkatalog repo → nazwany jest korzeń repo | T3-049, project-settings „Projects inside another repository” | `options_*` |
| WT-02 | Prefiks gałęzi jest walidowany `git check-ref-format`; podgląd pokazuje pełną nazwę. | spacja, `..`, `~^:?*[\`, początek `-` lub `/`, koniec `.lock`/`.`, podwójny `//` → błąd z nazwą reguły; pusty prefiks dozwolony; istniejąca gałąź → błąd z propozycją `-2` | project-settings „Branch naming” | `branch_*` |
| WT-03 | Ref startowy musi rozwiązywać się do commita; zdalny oznaczony „pobierze się”. | ref zaczynający się od `-` odrzucony; tag i skrót dozwolone; brak refa → komunikat z nazwą | T3-049 | `start_ref_*` |
| WT-04 | `plan()` (próba na sucho) pokazuje: gałąź, ścieżkę, commit bazowy, skrypt setup (tekst, plik, hash, czy zatwierdzony, czy start agenta czeka), skrypt cleanup, pliki do skopiowania (`.worktreeinclude`), współdzielone ścieżki (istniejące/brakujące), submoduły z `.gitmodules` i tryb, sparse. Nic nie zapisuje na dysku. | zepsuty `agent.json` → błąd z nazwą pliku, bez częściowego planu; `shared` wychodzący poza repo → błąd | project-settings, t3-json | `plan_*` |
| WT-05 | Tryb „istniejący worktree”: ścieżka musi być na liście `git worktree list` tego repo (albo główny checkout). | ścieżka spoza listy → odmowa; katalog zniknął → „prunable”, odmowa z poleceniem prune; zajęty przez trwającą turę → `in_use` | T3-049 `composer.previousWorktree` | `existing_*` |
| WT-06 | `discover_repos(folder)`: repozytoria poziom niżej i jeden głębiej w katalogach niebędących repo; pomija linked worktree, ukryte, `node_modules`, wpisy `ignoreRepositories` z `t3.json`. Domyślny wybór: wszystkie, gdy ≤ 8, inaczej żadne; repo bez commitów wykluczone. | folder będący repo → jedno repo (on sam) | multi-repo-projects | `discover_*` |
| WT-07 | Akcje projektu (`actions()`): `t3.json` `scripts[]` z `icon`, `runOnWorktreeCreate`, `async`, `runOnSettle`, `stopOnSettle`, `previewUrl`, `autoOpenPreview` + `commands[]` z `agent.json`; stabilne `id` (kolizje → `-2`). | > 50 akcji → obcięte z ostrzeżeniem; pusty `command` pominięty | t3-json „Project actions” | `actions_*` |

### B. Zadanie utworzenia: log, kod wyjścia, anulowanie, wycofanie (`workspace/job.rs`)

| ID | Czynność → oczekiwany wynik | Brzeg | Test |
|---|---|---|---|
| WT-10 | Zadanie wysyła `Step…`, `Ready(worktree)` (gałąź i katalog gotowe, skrypt jeszcze nie), `Output` per linia, `Done`. Log w pliku zawiera komendę, linie i `exit 0`. | `Ready` zawsze przed setup; `wait_for_setup` mówi, czy agent ma czekać na `Done` | `job_success_*` |
| WT-11 | Setup kończy się kodem ≠ 0 → `SetupFailed(Failure{stage=Setup, exit_code=Some(n), tail, log})`, worktree **zostaje** (jak dziś), `Done(Ok)`. | zabity sygnałem → `signal`, `exit_code=None`; limit czasu → `timed_out` | `job_setup_failure_*` |
| WT-12 | Błąd przed utworzeniem (zły ref, gałąź istnieje, katalog zajęty, zepsuty approvals) → `Done(Err(Failure{stage=Validate/Worktree}))`, nic nie powstało, brak pliku logu bez wyjścia. | komunikat nie zmienia się względem `create` | `job_fails_before_*` |
| WT-13 | Anulowanie w trakcie setup zabija grupę procesów (≤ 2 s) i **wycofuje** świeży worktree + gałąź, jeśli nic nie jest „at risk”; `Done(Cancelled{rolled_back:true})`. | skrypt zmienił plik śledzony → worktree zostaje (`rolled_back=false`, powód); anulowanie przed startem → nic nie powstaje; anulowanie po `Done` → no-op | `job_cancel_*` |
| WT-14 | Błąd po `worktree add` (np. nieczytelny plik z `.worktreeinclude`) wycofuje worktree i gałąź; po błędzie nie ma osieroconego worktree. | wycofanie niemożliwe (ryzyko) → worktree zostaje i `Failure.message` mówi gdzie | `job_rolls_back_*` (unix) |
| WT-15 | Błąd submodułu to ostrzeżenie (`Warning{stage=Submodules}`), worktree użyteczny. | `submodules=recursive` pobiera zagnieżdżone | `job_submodule_*` |
| WT-16 | Log: `0600`, limit rozmiaru z notą o obcięciu, `prune_logs` zostawia N najnowszych; log nie zawiera zmiennych środowiska. | brak katalogu logów → tworzony | `log_*` |
| WT-17 | Zgoda: tekst zmieniony po zobaczeniu → skrypt nie startuje, `Step` mówi „zmieniony od zgody”; `approval_status` pokazuje zatwierdzone/niezatwierdzone; `revoke` cofa zgodę (następne utworzenie pyta). | dwa rodzaje o tym samym tekście: cofnięcie dotyczy obu (opisane) | `approval_*` |
| WT-18 | Skrypty `runOnSettle`: uruchamiane po kolei w worktree sesji, tylko zatwierdzone i nigdy w głównym checkoucie; błąd jednego nie blokuje następnych; wynik per skrypt. `stopOnSettle` zwracane jako lista do zamknięcia przez terminal. | skrypt niezatwierdzony → `NeedsApproval` | `settle_*` |

### C. Inwentarz i odzyskiwanie (`workspace/recover.rs`)

| ID | Czynność → oczekiwany wynik | Brzeg | Test |
|---|---|---|---|
| WT-20 | `inventory()` klasyfikuje: `Active` (sesja go zna), `Orphan` (Agent go zrobił, brak sesji), `Missing` (zarejestrowany, katalog zniknął), `Unmarked` (pod katalogiem Agenta bez znacznika — przerwane tworzenie), `Foreign` (użytkownika). Każdy z listą ryzyka. | Foreign nigdy nie ma akcji usuń | `inventory_*` |
| WT-21 | `prune()`: `git worktree prune` tylko dla zniknietych katalogów + usunięcie gałęzi **tylko** gdy jej czubek == `adeBase` (brak pracy). | gałąź z commitami zostaje i jest wymieniona | `prune_*` |
| WT-22 | `adopt(ścieżka, ref)` oznacza `Unmarked` jako worktree Agenta. | spoza katalogu Agenta → odmowa; zły ref → odmowa | `adopt_*` |
| WT-23 | Usunięcie osieroconego: brudne/niescalone → `Confirm(lista)` i nic się nie dzieje; po potwierdzeniu listy usuwa; plik dopisany po potwierdzeniu zatrzymuje usunięcie (istniejące `discard`). Współdzielone linki nie są usuwane z celem. | Foreign/Unmarked → odmowa | `orphan_*` |
| WT-24 | `sweep()` (reguły: nieaktywne N dni, odłożone, scalone) → werdykty `Remove`/`Keep(powód)`; polityka „Keep local changes”: `Uncommitted` / `AnyLocal` / `EditedTracked`; aktywne, zajęte, współdzielone i niepushowane commity — zawsze `Keep`. `apply` usuwa tylko `Remove` przez `discard` bez potwierdzeń, więc każde ryzyko = nie usuwa. | polityka nie zwalnia z ochrony commitów | `sweep_*` |

### D. Wielorepozytoryjny układ (`workspace/plan.rs`, `workspace/job.rs`)

| ID | Czynność → oczekiwany wynik | Brzeg | Test |
|---|---|---|---|
| WT-30 | Nowy worktree dla wybranych repozytoriów tworzy katalog układu z worktree każdego repo na tej samej gałęzi; baza per repo = baza projektu jeśli istnieje, inaczej domyślna repo. | błąd w drugim repo wycofuje pierwsze; niewybrane repo nigdy nie jest linkowane | `layout_*` — **test** |
| WT-31 | Pliki projektu poza repozytoriami są linkowane (nie kopiowane) do układu. | link wychodzący poza katalog odrzucony; sam katalog układu pomijany | `layout_*` — **test** |
| WT-32 | Własny `worktreeLayout.create/remove` z `t3.json` | — | **otwarte** (patrz „Otwarte”) |

### E. Warstwa web (`worktrees.ts`, `worktrees-ipc.ts`, `worktrees.tsx`)

| ID | Czynność → oczekiwany wynik | Brzeg | Test |
|---|---|---|---|
| WT-40 | Przełączanie trybu `local → new → existing` (skrót `mod+shift+x`) pomija niedostępne tryby; `mod+shift+l` wybiera ostatni użyty worktree. | brak poprzedniego → skrót nie robi nic, komunikat | `worktrees.test.ts` |
| WT-41 | Reduktor zadania składa zdarzenia w stan: kroki, linie logu (limit okna), `failure` z kodem, `cancelled`, `done`; powtórzone zdarzenie (po ponownym dołączeniu) nie dubluje linii. | `Done` przed `Ready`, pusty log | `worktrees.test.ts` |
| WT-42 | Komponenty: `WorktreeToolbar`, `ScriptApprovalDialog`, `WorktreeJobPanel`, `WorktreeInventory`, `RepositoryPicker` renderują dostępne nazwy (role/aria), pokazują dokładny tekst skryptu, kod wyjścia i ścieżkę logu. | długie nazwy gałęzi nie rozpychają paska (`truncate` + `title`) | `worktrees.test.tsx` (SSR) |
| WT-43 | E2E na zbudowanej aplikacji: opcje, plan, zadanie z zepsutym skryptem (kod wyjścia + log), anulowanie, inwentarz po przerwanym tworzeniu | — | `e2e/worktrees.e2e.ts` (10 testów, typecheck/lint/fmt zielone) — **napisane, nieuruchomione**: wymaga rejestracji komend w `main.rs` i zbudowanej aplikacji komend |

## Otwarte

- WT-32 `worktreeLayout.create/remove` (T3): wymaga osobnej zgody per komenda, zmiennych `T3_WORKTREE_*`, weryfikacji, że
  skrypt tworzy linked worktree na `T3_WORKTREE_BRANCH`, i wycofania. Następny krok: `job::run_layout` na wzór `run_script`
  + `approval_status` rodzaju `LayoutCreate/LayoutRemove`.
- „Fast worktree checkout” (Labs, APFS CoW), „Worktree location” per maszyna i `worktreeSparsePatternsPath`: wymagają ustawień
  w `store.rs` (poza zakresem). `sparse` w `Plan` jest dziś zawsze puste.
- Czas „odłożenia” sesji: `store.rs` go nie zapisuje; `worktree_sweep` używa `updated` jako zastępnika (reguła
  `settled_days` jest więc przybliżona do czasu ostatniej aktywności).
- Test powiązania typów TS z `bindings.ts` (`worktrees.bindings.test.ts`, kod w sekcji „Integracja”) nie jest w repo, bo
  nie skompiluje się przed regeneracją bindingów; sprawdziłem go na kopii z wygenerowanymi bindingami (zielony).
- Automatyczne sprzątanie na starcie/co godzinę: `sweep` jest gotowy, harmonogram po stronie `main.rs`.

## Dowody

Sekcja „Wyniki” poniżej. Polecenia uruchamiane w katalogu `ade/` z `CARGO_TARGET_DIR=/tmp/ade-worktrees-target`.

## Wyniki

Rdzeń Rust, `ade/core/src/workspace{.rs,/plan.rs,/job.rs,/recover.rs,/layout.rs}`:

- `cargo test -p ade-core --lib workspace::` → **111 zielonych** (48 istniejących przed zmianą + 63 nowe), 0 błędów.
- `cargo check -p ade --all-targets` (GPUI, używa `create`/`Progress`/`Creation`) → bez błędów i ostrzeżeń: kontrakt
  starego API nie zmienił się.
- Testy mutacyjne (czerwone → zielone): `undo()` jako no-op → 5 testów czerwonych (anulowanie/wycofanie); ignorowana flaga
  anulowania → 3 czerwone; pominięcie listy ryzyka przy usuwaniu `Unmarked` → 1 czerwony. Po przywróceniu 105/105 (potem 111).
  Testy w `plan.rs` powstały razem z implementacją, **bez** osobnego czerwonego kroku przed kodem.
- Błąd znaleziony testem: `unique_commits` z `--exclude=refs/heads/x` nie wykluczał gałęzi dla `--branches` (poprawione na
  `--exclude={branch}`); `discard_layout` początkowo traktował świeżo policzone ryzyko jako potwierdzone (poprawione).

Warstwa Tauri, `ade/tauri/src/worktrees.rs`:

- `cargo check -p ade-tauri --tests --locked` i `cargo test -p ade-tauri --locked worktrees` w **kopii roboczej** `ade/`
  z dopisanym `mod worktrees;`, `.manage(...)` i 19 komendami (oryginalnego `main.rs` nie ruszałem) → **7 zielonych**,
  bez ostrzeżeń po usunięciu dwóch nieużywanych funkcji i `#[allow(dead_code)]` na `spawn_creation` (do czasu wpięcia).
- Test bindingów specta uruchomiony **tylko na kopii** z dopisanymi rejestracjami (`cargo test -p ade-tauri --locked` → 21 zielonych, w tym bindings; wygenerowane typy zgodne z `worktrees.ts` według `tsc`). Na prawdziwym `ipc.rs`/`bindings.ts` **nie uruchomiony** (nie moja edycja).

Warstwa web, `ade/web`:

- `bunx vitest run` → **158 zielonych** w 16 plikach, w tym `worktrees.test.ts` (30) i `worktrees.test.tsx` (24).
- Mutacje: usunięcie deduplikacji zdarzeń, zezwolenie na `remove` dla `in_use` i dla `foreign` → 4 testy czerwone;
  po przywróceniu zielone.
- `bun run typecheck`, `bun run lint`, `bun run fmt` → czyste dla całego pakietu.
- `e2e/worktrees.e2e.ts`: tylko `playwright test --list` (10 testów wykryte) oraz typecheck. **Nie uruchomione.**

Niewykonane (wprost):

- `cargo clippy --all-targets --locked -- -D warnings`: **brak clippy w toolchainie 1.100.1** (`cargo-clippy` nie jest
  zainstalowany) — kontrola CI z `CONTRIBUTING.md` nie była wykonana. `cargo fmt --check`: pliki zmienione przeze mnie
  przechodzą `rustfmt --check` z `ade/rustfmt.toml`; całego crate'a nie sprawdzałem (inni mają brudne zmiany).
- Test jednostkowy komponentów w prawdziwym oknie (fokus, klawiatura, animacje) — tylko SSR; wymaga e2e po integracji.

## Integracja (dla wątku głównego)

**1. `ade/tauri/src/main.rs`**: `mod worktrees;`; w buildzie `.manage(worktrees::Worktrees::default())`; w
`generate_handler!` dopisać `worktrees::` + każdą z 19 komend: `worktree_options`, `worktree_plan`,
`worktree_branch_preview`, `worktree_actions`, `worktree_job_start`, `worktree_job_events`, `worktree_jobs`,
`worktree_job_cancel`, `worktree_job_log`, `worktree_approvals`, `worktree_approve`, `worktree_revoke`,
`worktree_inventory`, `worktree_prune`, `worktree_adopt`, `worktree_remove`, `worktree_layout_discard`, `worktree_sweep`,
`worktree_settle`. Zdarzenia idą na kanale `worktree-job` (`JobEvent { job, seq, event }`). Uprawnienia: komendy własne
aplikacji, `capabilities/default.json` nie wymaga zmian, o ile inne komendy jej nie wymieniają (sprawdź, jak `review_*`).

**2. `ade/tauri/src/ipc.rs`**, test `bindings_match_the_rust_types`, po `.register::<crate::files::EditorDraft>()`:
`ade_core::workspace::plan::{Options, Plan, Pick, BranchPreview, Action}`,
`ade_core::workspace::job::{Event, Outcome, ScriptStatus, Settled, WorktreeInfo}`,
`ade_core::workspace::recover::{Entry, Pruned, Rules, Verdict}`, `ade_core::workspace::layout::Layout`,
`crate::worktrees::{JobEvent, JobInfo, JobSummary, LogChunk, Removal, SweepEntry, ActionsView}`.
Potem `UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked`. Sprawdzone na kopii: test przechodzi, typy dostają nazwy
`WorktreeEvent`, `WorktreeLayout`, `EntryKind` (przez `#[serde(rename)]` w rdzeniu, bo `Event`, `Layout` i `Kind` już
istnieją w `bindings.ts`; JSON się nie zmienia).

**3. `start_in_worktree` (GIT-01)**: zamiast własnej pętli można wołać
`worktrees::spawn_creation(&app, &project, &id, creation, consent)` → `(JobInfo, Receiver<Event>)`; `Event::Done` jest
ostatnie. Po wpięciu usunąć `#[allow(dead_code)]` z tej funkcji. Kontrakt błędu skryptu: `Event::SetupFailed(Failure)` lub
`Outcome::Created { setup_failure: Some(..) }` (worktree zostaje, sesja może wystartować), `Outcome::Failed` (nic nie
powstało), `Failure { exit_code, signal, timed_out, tail, log }`. Szkic rozmowy nie jest dotykany przez zadanie.

**4. Web.** Komponenty z `ade/web/src/worktrees.tsx`; wrappery z `worktrees-ipc.ts` (bez zmian w `ipc.ts`).
- Pasek kompozytora: `<WorktreeToolbar project choice onChange turnRunning />` (stan `choice` trzyma szkic; start:
  `initialChoice(options, readRemembered(localStorage, project))`; po starcie `remember(localStorage, project, {...})`),
  obok `<ProjectActionsMenu project onRun />` (uruchomienie = karta terminala w sesji).
- Przed startem: `useWorktreePlan(...)` → `<PlanSummary plan>`; jeśli `scriptToApprove(plan)` → `<ScriptApprovalDialog>`;
  `consentFor("approve"|"skip", script)` → argument `consent` w `worktreeJobStart`.
- Po starcie: `<WorktreeJobPanel job={info.job} onRetry>`; agent startuje, gdy `mayStartAgent(state)`; ścieżka sesji:
  `workspacePath(state)`.
- Ustawienia/strona projektu: `<WorktreeInventory project />` (lista, usuwanie z potwierdzeniem, przejęcie, „Forget”).
- Paleta: `paletteItems(actions)` (id `script.<id>.run`); skróty do `keys.ts`: `composer.workspace` (mod+shift+x →
  `cycleMode`), `composer.previousWorktree` (mod+shift+l → `reusePrevious`), `composer.branch` (mod+shift+g → otwiera
  `BaseRefPicker`). Do `index.css` nic nie dopisywałem: używam tylko już zaimportowanych modułów ui.
- Po regeneracji bindingów dodać `ade/web/src/worktrees.bindings.test.ts` (tylko typy, sprawdzany przez `bun run typecheck`):

```ts
// The hand-written wire types of worktrees.ts must say what the generated ones say. A rename or a new field in the Rust
// types turns this file red at `bun run typecheck`, before it can turn a screen blank.
import { expectTypeOf, test } from "vitest";
import type * as B from "./bindings";
import type * as W from "./worktrees";

type Same<A, B> = [A] extends [B] ? ([B] extends [A] ? true : false) : false;
const same = <T extends true>(_: T) => {};

test("the wire types follow the generated bindings", () => {
  same<Same<W.Options, B.Options_Serialize>>(true);
  same<Same<W.Plan, B.Plan_Serialize>>(true);
  same<Same<W.Pick, B.Pick_Serialize>>(true);
  same<Same<W.BranchPreview, B.BranchPreview_Serialize>>(true);
  same<Same<W.Action, B.Action_Serialize>>(true);
  same<Same<W.ActionsView, B.ActionsView_Serialize>>(true);
  same<Same<W.Failure, B.Failure_Serialize>>(true);
  same<Same<W.WorktreeEvent, B.WorktreeEvent_Serialize>>(true);
  same<Same<W.JobEvent, B.JobEvent_Serialize>>(true);
  same<Same<W.Outcome, B.Outcome_Serialize>>(true);
  same<Same<W.Removal, B.Removal_Serialize>>(true);
  same<Same<W.Rules, B.Rules_Serialize>>(true);
  same<Same<W.Settled, B.Settled_Serialize>>(true);
  expectTypeOf<W.Entry>().toEqualTypeOf<B.Entry>();
  expectTypeOf<W.EntryKind>().toEqualTypeOf<B.EntryKind>();
  expectTypeOf<W.WorktreeInfo>().toEqualTypeOf<B.WorktreeInfo>();
  expectTypeOf<W.Pruned>().toEqualTypeOf<B.Pruned>();
  expectTypeOf<W.JobInfo>().toEqualTypeOf<B.JobInfo>();
  expectTypeOf<W.JobSummary>().toEqualTypeOf<B.JobSummary>();
  expectTypeOf<W.LogChunk>().toEqualTypeOf<B.LogChunk>();
  expectTypeOf<W.SweepEntry>().toEqualTypeOf<B.SweepEntry>();
  expectTypeOf<W.ScriptStatus>().toEqualTypeOf<B.ScriptStatus>();
  expectTypeOf<W.Verdict>().toEqualTypeOf<B.Verdict>();
  expectTypeOf<W.WorktreeLayout>().toEqualTypeOf<B.WorktreeLayout_Serialize>();
});
```

**5. Testy do uruchomienia po wpięciu:** `cargo test -p ade-core --lib workspace::` (111), `cargo test -p ade-tauri --locked`,
`bun run typecheck && bun run lint && bun run fmt && bun run test` w `ade/web`, `bun run e2e -- worktrees` (10 testów,
potrzebuje zbudowanej aplikacji w `ADE_APP`).

**6. Świadome różnice względem T3:** setup z `agent.json` nadal czeka (agent startuje po nim), z `t3.json` bez
`"async": false` agent startuje od razu (`Ready.wait_for_setup=false`); układ wielorepozytoryjny używa `agent.json`
każdego repo; `worktreeLayout.create/remove` otwarte (patrz „Otwarte”).
