# Project settings: edytor skryptów projektu (T3-110..115)

Stan: kod napisany, **część Rust nie została ponownie uruchomiona po ostatnich poprawkach** (patrz „Niepotwierdzone”).

## Co jest

| Plik | Rola |
| --- | --- |
| `ade/tauri/src/project_settings.rs` + `project_settings/{model,json,diff,write,edit,service}.rs` | 4 komendy Tauri, model (specta), edycja JSON z zachowaniem kolejności, diff, zapis atomowy, planowanie zmian i skutków |
| `ade/tauri/src/project_settings/{tests.rs,contract.json}` | 47 testów Rust; `contract.json` dzielony z testami TS |
| `ade/web/src/project-settings-ipc.ts` | typy i wywołania IPC (ręczne odbicie typów Rust) |
| `ade/web/src/project-settings-model.ts` | formularz, walidacja, mapowanie na `Change`, teksty |
| `ade/web/src/project-settings-views.tsx` | widoki czyste (lista, formularz, przegląd zmian, źródła, układ) |
| `ade/web/src/project-settings.tsx` | `ProjectScriptDialog`, `ProjectSettings` |
| `ade/web/src/project-settings*.test.ts(x)` | 37 testów vitest |
| `ade/web/e2e/project-settings.e2e.ts` | 8 scenariuszy Playwright przez komendy IPC |

## Kontrakt

- `ProjectScriptDialog` (`./project-settings.tsx`): `{ session: string } | { project: string }` oraz `close: () => void`, opcjonalnie `mode: "add" | "manage"`. `session` = id SessionMeta; Rust sam znajduje repozytorium albo izolowany folder scratch, ścieżek z JS nie ufa. `project` (pusty wątek przy dowolnym projekcie) musi być projektem znanym Store.
- `ProjectSettings({ project })`: Akcje, Źródła, Układ worktree (tylko odczyt), zatwierdzenia skryptów (istniejący `ApprovalsView`).
- Komendy: `project_settings_read(target)`, `project_settings_preview(target, revision, change)`, `project_settings_apply(target, token, acknowledged)`, `project_settings_cancel(token)`. Zdarzenie `project-settings-changed` `{folder}` po zapisie.

## Zasady bezpieczeństwa

- Dwie fazy: `preview` niczego nie zapisuje, `apply` zapisuje dokładnie przejrzany tekst. Token jednorazowy, 10 min, limit 32, związany z folderem.
- Rewizja = hash obu plików (`t3.json`, `agent.json`); zmiana po odczycie lub po przeglądzie = odmowa, plik nietknięty.
- Usunięcie wymaga `acknowledged`.
- Zapis: temp + rename (nowy plik: hard_link bez nadpisania), globalny mutex, ponowne sprawdzenie hasha tuż przed podmianą, zachowane uprawnienia. Odmowa dla symlinka, nie-pliku, >1 MiB, uszkodzonego JSON, zduplikowanych kluczy.
- Nieznane klucze i ich kolejność zostają; zmieniane są tylko klucze ruszone przez formularz.
- Zapis nigdy nie uruchamia ani nie zatwierdza skryptu. Zatwierdzenia to ten sam hash tekstu (`workspace::approved`) co w istniejącym kodzie; zmiana tekstu = ponowna zgoda.

## Co uruchomiono (Studio, scratch `/tmp/ade-t3-6517.S7fUck/project-settings`, HOME tymczasowy)

- Faza czerwona: Rust 47/47 testów padło na `todo!()`; TS model padł na brakującym module.
- Centralny przebieg rodzica (`studio-bind8b.log`): project_settings 43/47. Cztery porażki poprawione u źródła (niżej).
- vitest `src/project-settings`: **37/37** (model 17, widoki 20), po ostatnich zmianach.
- `tsc --noEmit`: zero błędów w plikach `project-settings*` i `e2e/project-settings.e2e.ts`. (W całym projekcie jest jeden cudzy błąd: `src/providers.test.ts(118,5)`.)
- `oxlint` na plikach `project-settings*` i e2e: 0 ostrzeżeń, 0 błędów (w tym `no-control-regex` usunięte helperem `hasControl`).
- `oxfmt --check`: czysto (pliki sformatowane na Studio i skopiowane z powrotem).
- Poprawka importu: `./worktrees` rozwiązywało się do `worktrees.ts`, teraz `./worktrees.tsx` (tak jak `workspace-picker.tsx`).

## Niepotwierdzone

1. **Cztery poprawki Rust nie zostały ponownie uruchomione** (zakaz cargo na Studio): osierocone `"async": false` w `update_t3_entry`, zaostrzony/rozluźniony test diffu, kompletny `contract.json`, kanoniczna ścieżka w teście zatwierdzeń.
2. `cargo clippy --all-targets --locked -- -D warnings` i `cargo fmt --check` nie były uruchomione na tych plikach.
3. E2E Playwright **nie uruchomiony**, wymaga zarejestrowanych komend i zbudowanej aplikacji. Zakłada, że sesja `a` z `cwd` w repo wystarcza do `Target::Session`.
4. Brak porównania wizualnego z T3 i brak sprawdzenia dialogu w prawdziwym oknie.
5. Ostrzeżenia dead-code do czasu rejestracji modułu i komend w `main.rs`.

## Znane braki

- Brak pola przechwytu skrótu (jest tylko podpowiedź `script.<id>.run`).
- Selektor ikony używa nazw tekstowych, nie glifów T3.
- Układ (setup/cleanup/worktree) tylko do odczytu; edytowalne są akcje.
- Dziedziczenie T3 „Project override → Environment → t3.json” niezaimplementowane.
- Nie sprawdzono pomijania `runOnWorktreeCreate` dla agentów poniżej pełnego dostępu.
