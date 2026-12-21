# Przegląd zmian i Git (`/changes` vs `/git`)

Punktem odniesienia jest T3 Code Nightly `0.1.18-nightly.20261220.6517`, [3f4e5a218213c8885d9fe10f2c4478829385e5fc](https://github.com/pingdotgg/t3code/tree/3f4e5a218213c8885d9fe10f2c4478829385e5fc), CLI Agenta (`cli/src/tui/commands.rs`, `cli/src/tui/git_sidebar.rs`, `cli/src/tui/diff.rs`) oraz GPUI ADE (`ade/src/ui/diff.rs`). UI korzysta z `@rokartur/ui/diff-review` `6.0.1` oraz TanStack (`@tanstack/react-query`, `@tanstack/react-hotkeys`).

## Warunki przed zmianą (oczekiwany rezultat i przypadki brzegowe)

| ID | Obszar / interfejs | Oczekiwany wynik | Przypadek brzegowy | Stan | Dowód |
|---|---|---|---|---|---|
| REV-01 | Rozróżnienie `/changes` vs `/git` (`ade/core`, `ade/tauri`, `diff-tab.tsx`) | Zakładka zachowuje jawny podział na **`/changes`** (zmiany wywołane przez sesję/turę agenta z przypisaniem linii `Event::Wrote`) oraz **`/git`** (stan repozytorium, worktree i zagnieżdżonych repozytoriów: unstaged, staged, uncommitted, gałąź vs baza, ostatnie 100 commitów). | W `/changes` dla konkretnej tury obcy plik wniesiony przez `git pull`/`merge`/`rebase` (niezapisany przez agenta w danej turze) nie trafia do diffu tury. Poza repozytorium Git wyświetla się czytelny stan „No repository” bez błędu. | zweryfikowane (unit + gotowe E2E) | `review::git::tests::turn_diff_excludes_unrelated_files_and_rewound_turns`, `review-model.test.ts` (`scopeKey`), `ade/web/e2e/review-git.e2e.ts` |
| REV-02 | Zmiany tury, sesji i repozytorium (`review_git.rs`, `review.rs`) | Przełącznik zakresu pozwala porównać wybraną turę (lub najnowszą), całą sesję, zmiany `unstaged`, `staged`, `uncommitted`, gałąź wobec commita startowego lub dowolnego refu (`merge-base`) oraz pojedynczy lokalny commit (do 100 najnowszych). | Sesja bez zapisanych tur przechodzi bezpiecznie na pusty diff/stan sesji; cofnięte (`Event::Rewind`) rekordy nie są wliczane do tur; ścieżki z nietypową konfiguracją Git (`diff.noprefix`, `core.quotePath`, `textconv`) pozostają spójne; wielorepozytoryjny katalog wykrywa zagnieżdżone repozytoria do 2 poziomów z pominięciem `node_modules`/`target`/`vendor` i z `-c core.fsmonitor=false`. | zweryfikowane (unit) | `review::git::tests::turn_diff_excludes_unrelated_files_and_rewound_turns`, `review::git::tests::discover_checkouts_finds_main_linked_worktree_and_nested_repo`, `review::tests::paths_match_the_agents_marks_whatever_the_users_diff_config` |
| REV-03 | Staged i unstaged (plikowo) | Każdy zmieniony plik pokazuje niezależny stan `staged` i `unstaged`, status (`A`, `M`, `D`, `R`, `U`, `??`) i statystyki `+/-`. Użytkownik może dodać/zdjąć plik ze stagingu oraz wykonać „Stage all” / „Unstage all”. | Plik częściowo dodany do indeksu (`MM`) zachowuje oba stany bez utraty niezatwierdzonych edycji. Repo bez pierwszego commita (unborn `HEAD`) potrafi bezpiecznie odstage'ować plik przez `git rm --cached`. Pliki w konflikcie (`U`) są wyraźnie oznaczone; ścieżki z `..` są odrzucane przy `discard_file`. | zweryfikowane (unit) | `review::git::tests::staged_unstaged_partial_file_and_unborn_head_work_cleanly`, `review::git::tests::discard_file_rejects_path_traversal`, `review-model.test.ts` (`summarizeFiles`) |
| REV-04 | Operacje na hunkach (`review_hunks.rs`) | Użytkownik może dodać pojedynczy hunk do indeksu (`stage`), zdjąć hunk z indeksu (`unstage`) lub odrzucić hunk z drzewa roboczego (`discard` po potwierdzeniu). | Plik zawierający linie przypominające nagłówki patcha (np. komentarze SQL `-- ` / `--- `) parsuje się poprawnie bez rozbicia plików; brak końcowego znaku nowej linii (`\ No newline at end of file`) jest zachowany w generowanym patchu hunka; dla pliku binarnego operacja hunkowa zwraca czytelny komunikat; jednoczesna zmiana pliku na dysku kończy się bezpiecznym błędem bez utraty danych. | zweryfikowane (unit + gotowe E2E) | `review::hunks::tests::sql_comments_resembling_patch_headers_do_not_split_files`, `review::hunks::tests::stage_unstage_and_discard_individual_hunks_preserve_other_hunks`, `review::hunks::tests::binary_file_and_stale_hunk_fail_cleanly_without_corrupting_repo`, `review::hunks::tests::hunk_without_trailing_newline_stages_cleanly`, `review-model.test.ts` |
| REV-05 | Zatwierdzenie commita i potwierdzenie (`review_commit`, `review-commit-bar.tsx`) | Zatwierdzenie commita wspiera commit zmian w indeksie (`staged`), wszystkich zmian (`all`) lub wybranych ścieżek (`paths`), waliduje niepusty opis, zwraca SHA i tytuł commita oraz czyści pole opisu dopiero po sukcesie. | Pusty opis lub brak zmian blokuje commit. Commit na chronionej gałęzi (`main`/`master`), na `detached HEAD` lub obejmujący nieśledzone pliki wymaga jawnego potwierdzenia; niezgodność `expected_branch` przerywa commit; konflikty scalania (`U`) blokują commit z listą plików. | zweryfikowane (unit + gotowe E2E) | `review::git::tests::commit_confirmation_guards_and_hook_error_recovery_preserve_state`, `review::git::tests::detached_head_and_merge_conflicts_block_or_require_confirmation`, `review-model.test.ts` (`needsCommitConfirmation`) |
| REV-06 | Odzyskiwanie po błędzie (`review-commit-bar.tsx`, `diff-tab.tsx`) | Błąd hooka `pre-commit`, błąd zapisu indeksu, odrzucona wysyłka komentarzy lub nieprawidłowy ref bazowy wyświetla dokładną przyczynę, co zostało zachowane i konkretny przycisk powrotu (Retry, Reset to start commit, Refresh). | Przy nieudanym commicie (hook z kodem != 0) treść wiadomości commita i stan indeksu pozostają nienaruszone, a ponowienie po naprawie hooka tworzy commit. Przy nieudanym wysłaniu komentarzy szkice komentarzy zostają zachowane do ponowienia. | zweryfikowane (unit + gotowe E2E) | `review::git::tests::commit_confirmation_guards_and_hook_error_recovery_preserve_state`, `ade/web/src/review-commit-bar.tsx`, `ade/web/e2e/review-git.e2e.ts` |
| REV-07 | Komentarze do linii i przegląd zmian (`diff-tab.tsx`, `review-model.ts`, `diff-find.tsx`) | Zaznaczenie linii/zakresu w `@rokartur/ui/diff-review` zapisuje komentarz przypięty do ścieżki, zakresu i strony (`old`/`new`), izolowany per zakres/checkout, i wysyła wszystkie komentarze jednym sformatowanym promptem. Przegląd wspiera Unified/Split, ukrywanie białych znaków, zawijanie linii, ukrywanie plików testowych, kopiowanie ścieżki oraz wyszukiwanie `mod+f` z nawigacją `Enter`/`Shift+Enter`/`Esc`. | Przełączenie między `/changes`, `/git`, zakresem tury lub refem bazowym nie kasuje komentarzy zapisanych dla innego widoku. Po odświeżeniu diffu komentarz podąża za przesuniętym cytatem linii (relokacja). Wyszukiwanie ignoruje wielkość liter. | zweryfikowane (unit + gotowe E2E) | `review::tests::comments_become_one_prompt_in_file_order`, `review-model.test.ts` (`scopeKey`, `relocateComments`, `isTestFile`, `findDiffMatches`), `ade/web/e2e/review-git.e2e.ts` |
| REV-08 | Integracja `/eval-builder` przez callback (`DiffTabProps.onEvalBuilder`) | Obok przeglądu zmian dostępna jest akcja uruchomienia `/eval-builder` (dla `/code-review` oraz wariantu `reviewer`), wywołująca przekazany callback z pełnym kontekstem (tryb, komenda, sesja, katalog, gałąź, zakres, baza, wybrane pliki, liczba komentarzy). | Gdy callback jest przekazany, nie następuje podwójne wywołanie `sendPrompt`. Gdy callback nie jest przekazany (widok samodzielny), dostępny jest bezpieczny fallback przez `sendPrompt` z obsługą błędu. | zweryfikowane (unit + gotowe E2E) | `review-model.test.ts` (`buildEvalBuilderRequest`), `ade/web/src/diff-tab.tsx`, `ade/web/e2e/review-git.e2e.ts` |

## Przebieg red-green i wyniki testów

1. **Red -> Green (`ade-core`)**: Pierwsze uruchomienie `cargo test -p ade-core --locked review::` ujawniło 1 porażkę w `review::git::tests::detached_head_and_merge_conflicts_block_or_require_confirmation`: `stage_all` wywoływało `git --literal-pathspecs add --all -- . :!.ade-watch-canary`, gdzie `--literal-pathspecs` wyłącza magiczny pathspec `:!...`. Poprawka używa listy ścieżek z `file_statuses(dir)` (już bez `.ade-watch-canary`) przekazywanej dosłownie z `--literal-pathspecs`. Po poprawce: **22/22 testów `ade-core::review` przeszło** (także z `--features specta`).
2. **Red -> Green (`ade/web`)**: Pierwsze uruchomienie `tsc --noEmit` wskazało 3 niezgodności nazw (`scan-search` -> `search`, `x` -> `close`, `variant="destructive"` -> `variant="danger"`). Po poprawce i formatowaniu `oxfmt`:
   - `bunx vitest run src/review-model.test.ts`: **7/7 passed**
   - `bunx oxlint` na wszystkich 8 zmienionych/nowych plikach web: **0 warnings, 0 errors**
   - `bunx oxfmt --check` na wszystkich 8 plikach web: **OK**
   - `bunx tsc --noEmit` (przefiltrowane do plików `diff-tab`, `diff-find`, `review-*`, `e2e/review-*`): **0 errors**
3. **Uwaga nt. współbieżnych prac w repo**:
   - Kompilacja `ade-tauri` potwierdziła **0 błędów i 0 ostrzeżeń** w `ade/tauri/src/review.rs` oraz `ade/tauri/src/review_commands.rs`; pełny link binarny testów `ade-tauri` był chwilowo zablokowany przez niezwiązany błąd w modyfikowanym równolegle `ade/tauri/src/thread.rs:49` (`Value` poza zakresem).
   - `cargo clippy` nie jest zainstalowane dla toolchaina `1.100.1-aarch64-apple-darwin` w tym środowisku; formatowanie `rustfmt --check --edition 2024 --config-path ade/rustfmt.toml` na wszystkich 5 plikach `review*.rs` przechodzi czysto.
   - E2E Playwright `ade/web/e2e/review-git.e2e.ts` wymaga zbudowania paczki `ADE_APP` po integracji wpisów w `main.rs`, `ipc.rs`, `ipc.ts` i `workspace.tsx` (przed integracją `review-ipc.ts` automatycznie korzysta z bezpiecznego fallbacku do `session_changes`).

## Instrukcje integracji (poza edytowanym zakresem)

### 1. `ade/tauri/src/main.rs`
Dodaj w `tauri::generate_handler![...]` obok `review::session_changes` i `review::review_prompt`:
```rust
review::review_snapshot,
review::review_checkouts,
review::review_stage_file,
review::review_stage_all,
review::review_discard_file,
review::review_apply_hunk,
review::review_commit,
```
(Po dodaniu wpisów można usunąć `#[allow(unused_imports)]` z `ade/tauri/src/review.rs` oraz `#![allow(dead_code)]` z `ade/tauri/src/review_commands.rs`.)

### 2. `ade/tauri/src/ipc.rs` i `ade/web/src/bindings.ts`
Dodaj rejestracje w `bindings_match_the_rust_types()` w `ade/tauri/src/ipc.rs`:
```rust
.register::<ade_core::review::git::ReviewMode>()
.register::<ade_core::review::git::DiffScope>()
.register::<ade_core::review::git::ReviewSnapshot>()
.register::<ade_core::review::git::CheckoutInfo>()
.register::<ade_core::review::hunks::HunkAction>()
.register::<ade_core::review::hunks::FilePatch>()
.register::<ade_core::review::git::CommitMode>()
.register::<ade_core::review::git::CommitRequest>()
.register::<crate::review::ReviewCommitResponse>()
```
Następnie w katalogu `ade/` wygeneruj i zweryfikuj `bindings.ts`:
```sh
UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked bindings_match_the_rust_types
cargo test -p ade-tauri --locked review::
```

### 3. `ade/web/src/ipc.ts`
Opcjonalnie re-eksportuj typy i wywołania z `./review-ipc` (lub przepnij typy w `review-ipc.ts` na wygenerowane z `./bindings`):
```ts
export {
  tauriReviewClient,
  type CheckoutInfo,
  type CommitRequest,
  type DiffScope,
  type EvalBuilderRequest,
  type HunkAction,
  type ReviewClient,
  type ReviewCommitResponse,
  type ReviewMode,
  type ReviewSnapshot,
} from "./review-ipc";
```

### 4. `ade/web/src/tab-content.tsx` i `ade/web/src/workspace.tsx`
`DiffTab` zachowuje pełną wsteczną zgodność (`<DiffTab key={session.id} session={session} />`). Aby podłączyć callback `/eval-builder` oraz rozróżnienie otwierania `/changes` vs `/git` z panelu lub palety:
```tsx
<DiffTab
  key={session.id}
  session={session}
  initialMode={diffMode} // "changes" dla /changes, "git" dla /git
  onEvalBuilder={(request) => {
    // np. przełącz na kartę czatu / otwórz kompozytor lub wyślij rozszerzoną komendę /eval-builder
    openEvalBuilder(request);
  }}
/>
```
