# OPS-06 i diagnostyczna część CLI-09: kontrola i naprawa magazynu, `agent doctor` w oknie — kontrakt, kryteria, dowody

Wzorzec: T3 Code Nightly 0.1.18-nightly.20261220.6517, rewizja `3f4e5a218213c8885d9fe10f2c4478829385e5fc`
(`/tmp/ade-t3-6517.S7fUck/registry/t3`): `apps/server/src/cli/doctor.ts` i `doctor.test.ts`,
`apps/server/src/persistence/DatabaseMaintenance.ts`, `apps/web/src/components/settings/DatabaseStorageNotice.tsx`,
`StorageSettings.tsx` (`StorageCleanupSections`), `docs/user/background-service.md` („Reclaim database space”),
`docs/user/thread-migration.md`. Po stronie Agenta: `ade/core/src/store.rs` (format i naprawa dziennika),
`ade/core/src/wake.rs`, `ade/core/src/policy.rs`, `ade/tests/fixtures/store/0.1.123`, `cli/src/main.rs`
(`doctor_command`), `cli/src/api/mod.rs` (`Client::doctor`), `cli/docs/sessions.md`.

Moje pliki (innych nie zmieniam): `ade/tauri/src/doctor.rs`, `ade/tauri/src/doctor/*`, `ade/web/src/doctor-*`,
`ade/web/e2e/doctor.e2e.ts`, ten dokument. Bez nowych zależności, bez commitów, bez prywatnych kont i danych:
testy pracują na katalogach tymczasowych, a `agent doctor` w testach to atrapa na `PATH`.

## Odpowiednik scenariuszy T3 w magazynie Agenta

T3 trzyma stan w SQLite (`statev2.sqlite`, kopia V1 `state.sqlite`). Agent trzyma go w dziennikach z ramkami
`[u32 długość][u32 CRC-32][JSON]` w `~/.agents/app` (`index.log` ostatni-wygrywa, `sessions/<id>.log` tylko
dopisywane), w `settings.json`, `schedules.json` oraz w kopiach `*.corrupt[.N]` i `*.pre-migration[.N]`, które
robi sam `ade-core`. CLI trzyma swoje rozmowy w `~/.agents/sessions/<id>.jsonl`.

| T3 Code | Agent | Dlaczego |
|---|---|---|
| `t3 doctor` / `--dry-run` / `--fix` | `ade-tauri doctor` / `--dry-run` / `--fix` (plik wykonywalny aplikacji, „Agent doctor”), przed `instance::hand_off`, `log::capture`, `Store::open` i CEF | Uszkodzony magazyn, którego `Store::open` nie otworzy, zatrzymuje aplikację w `main.rs` (`exit(1)`). Doctor musi działać bez okna. `agent doctor` w `cli/` pozostaje kontrolą kont (CLI-09). |
| `Database: X, Y reclaimable.` | `Store: X, Y reclaimable.` — rozmiar magazynu i bajty rekordów `index.log` zastąpionych nowszym rekordem tej samej sesji, projektu lub układu | Jedyne „wolne strony” dziennika ostatni-wygrywa. Format bajtów jak `formatDatabaseBytes`. |
| `Reclaim database space` (VACUUM), zalecane gdy brak auto_vacuum albo ≥ 1 GiB | `Reclaim index space`: przepisanie `index.log` bez zastąpionych rekordów, po kopii `index.log.pre-repair`; zalecane, gdy indeks ma ponad 1 MiB i ponad 4× długość żywych rekordów (próg samej aplikacji, `compact_when_grown`, nie zadziałał), albo ≥ 1 GiB do odzyskania | Te same reguły co `Store::compact`: wszystkie rekordy nowszej wersji zostają, w tej samej kolejności i bajt w bajt. |
| Kopia V1 `state.sqlite` „kept for rolling back”, liczba projektów i wątków tylko w V1, usunięcie nigdy przez `--fix` | Kopie obok magazynu: `*.pre-migration*` (GPUI/M2), `*.corrupt*`, `*.pre-repair*`, `*.tmp*`; dla kopii indeksu liczba sesji i projektów, których brak w bieżącym indeksie; „Delete copies” nigdy zalecane, nigdy przez `--fix`, tylko dla kopii bez brakujących rekordów | `ade-core` nigdy sam nie kasuje kopii; to jedyna droga powrotu do starszej wersji. |
| `Settings file rejected: … T3 Code is using default settings` | `Settings file rejected: …` — `settings.json`, `schedules.json` i `policy.json`, z powodem; Agent nie otworzy okna, dopóki plik nie zostanie poprawiony | `Store::open` przerywa start na każdym z nich. Doctor tylko nazywa plik i powód, niczego w nim nie zmienia. |
| `DatabaseInUseError`: „Stop T3 Code server process N…” | „Quit Agent (process N) before repairing its store.” — gdy okno słucha na `instance.sock` albo inny proces trzyma blokadę `index.log`; podczas naprawy doctor trzyma blokadę `index.log`, więc okno uruchomione w trakcie nie otworzy magazynu | Okno nie trzyma stałej blokady; jedynym znakiem życia jest gniazdo instancji. |
| `checkReclaimSpace` (~2× miejsca) | To samo przed jakąkolwiek zmianą: kopia + nowy plik, ×1,1, w katalogu magazynu; komunikat „Repairing needs X of free disk space in DIR. Y is free.” | |
| `DatabaseRepairChangedError` | „The store changed after it was checked. Check it again.” — tożsamość (urządzenie, i-węzeł) i długość pliku sprawdzane pod blokadą tuż przed zmianą | |
| Interaktywny MultiSelect | Numerowana lista, zalecane zaznaczone; Enter = zalecane, numery = wybór, `n` lub koniec wejścia = nic | Bez nowych zależności. |
| Przycisk `Reclaim` w Ustawienia → Maintenance, restart serwera | Ustawienia → Diagnostics → sekcja „Database”: raport, naprawy bezpieczne przy działającym oknie (uprawnienia, końcówki dzienników sesji, przywrócenie sesji przez `Store::save_session`, usunięcie kopii) i dokładne polecenie do skopiowania dla napraw wymagających zamkniętego Agenta (`Reclaim index space`, naprawa `index.log`) | Gałąź „Copy command” T3 dla maszyn bez Reclaim w oknie. Okno samo kompaktuje indeks i obcina końcówkę przy starcie, więc te dwie naprawy w praktyce dotyczą magazynu, którego okno nie otworzy. |
| — | Dodatkowo: uprawnienia (pliki 0600; katalogi magazynu bez zapisu dla innych, katalogi diagnostyki 0700; właściciel; zapis dla właściciela, DOC-16), osierocone dzienniki sesji, dzienniki z nowszym formatem, `--no-session` | Zakres zadania OPS-06 w Agencie. |
| — (T3 nie ma kontroli kont) | CLI-09 w oknie: istniejące `agent doctor [--provider p]` uruchamiane na żądanie, wynik linia po linii, kod wyjścia i podsumowanie | `agent doctor` to diagnostyka kont Agent CLI. |

## Uzgodnione wejścia CLI

- Diagnostyka (wątek OPS-08..13), 20.12.2026: ten sam kształt `run(&args) -> Option<i32>`, kody 0/1/2, `-h/--help`
  kod 0. Kolejność w `main.rs`: `doctor::cli::run(&args).or_else(|| diagnostics::cli::run(&args))` zaraz po
  `--fake-agent`. Każdy moduł dopasowuje tylko dokładne słowo w `args[1]` (`doctor`, `triage`, `trace`,
  `feedback`); folder o tej nazwie otwiera się jako `Agent ./doctor`. Diagnostyka pomija procesy tego programu z
  pierwszym argumentem `doctor` przy szukaniu działającej aplikacji. Doctor raportuje i może tylko zmienić tryb
  (`chmod`) plików diagnostyki: katalogi `traces/`, `feedback/`, `triage/`, `triage/<czas>/` 0700; pliki
  `traces/ade.trace.ndjson` i `.1`–`.3`, `feedback/reports.json`, `triage/<czas>/context.md`,
  `triage/<czas>/triage-playbook.md` 0600. Nie przepisuje, nie obcina i nie usuwa ich; `triage/source/` pomija.
- Koordynator: propozycja wysłana 20.12.2026 (te same nazwy i kolejność, `doctor_inspect`, `doctor_repair`,
  `doctor_accounts`). Odpowiedź 20.12.2026 (nav15): podłącza `doctor::cli::run(&args)` i trzy komendy, bez
  wspólnych bindingów; doctor ma własny `ade/web/src/doctor-bindings.ts`.

## Kryteria (zapisane przed implementacją)

| ID | Oczekiwany wynik | Przypadek brzegowy | Test |
|---|---|---|---|
| DOC-01 | Kontrola jest tylko do odczytu: żadnego nowego pliku ani katalogu, bajty i czasy modyfikacji bez zmian; `--dry-run` wypisuje naprawy i „Dry run: nothing changed.” | `--fix --dry-run` niczego nie zmienia; brak `~/.agents/app` daje „No Agent store in <root>. Nothing to check.”, kod 0, katalog nie powstaje; kontrola nie tworzy `~/.agents/sessions` | `cli::tests::inspecting_and_a_dry_run_change_nothing_and_create_nothing`, `cli::tests::dry_run_wins_over_fix` |
| DOC-02 | Podsumowanie: rozmiar magazynu, bajty do odzyskania, liczba sesji, projektów, dzienników, rekordów zastąpionych; bajty w formacie T3 | 1 073 689 395 B to „1023.9 MiB”, a 1 073 689 396 B już „1.00 GiB”, nie „1024.0 MiB” (poprawka: pierwsza wersja tego wiersza podawała granicę o 1 B za nisko); 1 B i 0 B to „1 KiB” i „0 KiB” | `report::tests::bytes_read_as_t3_formats_them` |
| DOC-03 | `settings.json`, `schedules.json` i `policy.json`, których `Store::open` nie przyjmie, są nazwane z powodem: „Settings file rejected: <ścieżka>”, i Agent nie otworzy się do ich poprawy | Plik nie zmienia się w żadnym trybie; koperta nowszej wersji (`version`, `schema_version`) to „saved by a newer Agent”; ustawienia M2 to migracja przy następnym otwarciu z kopią `.pre-migration` | `inspect::tests::a_rejected_settings_file_is_named_with_its_reason_and_left_alone` |
| DOC-04 | Częściowa ostatnia ramka `index.log` lub dziennika sesji: naprawa kopiuje cały plik do `<plik>.corrupt` (albo `.corrupt.N`), potem obcina do ostatniej pełnej ramki; plik otwiera się ze wszystkimi pełnymi rekordami, kopia jest identyczna z oryginałem | Istniejąca kopia nie jest zastępowana; plik bez żadnej pełnej ramki (nieznany format) nie jest obcinany; dziennik, którego ostatni czytelny rekord pochodzi z nowszej wersji, nie jest obcinany (jak DAT-32); nieudana kopia zostawia plik bez zmian | `repair::tests::a_partial_tail_is_copied_then_cut_and_no_copy_is_replaced`, `an_unrecognized_log_is_never_cut`, `a_log_ending_in_a_newer_event_is_not_cut`, `a_failed_copy_leaves_the_log_untouched` |
| DOC-05 | Rekordy nowszej wersji (nieznany rodzaj w indeksie, nieznane zdarzenie w sesji) są liczone i zostają bajt w bajt po każdej naprawie | Sesja, projekt lub układ, których ostatni rekord jest nowszy, nie wracają po `Reclaim` do starszej wersji (te same reguły co `Store::open`) | `repair::tests::reclaim_keeps_every_newer_record_and_never_resurrects_an_older_one` |
| DOC-06 | `Reclaim index space` usuwa tylko zastąpione rekordy po kopii `index.log.pre-repair`; `Store::open` widzi potem te same sesje, projekty i układ; do odzyskania zostaje 0 B | Za mało miejsca: odmowa przed jakąkolwiek zmianą; plik zmieniony po kontroli: odmowa; nowy plik jest zablokowany przed podmianą, więc okno uruchomione w trakcie nie przejmie indeksu | `repair::tests::reclaim_drops_only_superseded_records_and_store_open_sees_the_same_state`, `a_repair_refuses_when_space_is_short_before_any_change`, `a_store_changed_after_the_check_is_not_repaired` |
| DOC-07 | `--fix` i tryb interaktywny odmawiają, gdy okno Agenta słucha na `instance.sock` albo inny proces trzyma blokadę `index.log`: „Quit Agent (process N) before repairing its store.”, kod 1, nic się nie zmienia | `--dry-run` zgłasza zajęty magazyn i kończy się kodem 0; PID podany, gdy da się go ustalić | `cli::tests::fix_refuses_while_agent_listens_and_changes_nothing`, `repair::tests::a_locked_index_is_reported_and_not_repaired` |
| DOC-08 | Pliki magazynu z dowolnym bitem grupy lub innych są wymienione, a `Restrict permissions` zdejmuje te bity (0644 → 0600); katalogi magazynu (`~/.agents/app`, `sessions/`, `blobs/`, `editor-drafts/`) tylko wtedy, gdy inni mogą w nich pisać (0775 → 0755; 0755 jest w porządku, tak je tworzy aplikacja); uzgodnione katalogi i pliki diagnostyki ściśle 0700/0600. Treść i czasy bez zmian; zmiana trybu przez otwarty uchwyt po sprawdzeniu tożsamości pliku | Plik innego właściciela jest zgłaszany, nie zmieniany; plik nieczytelny to błąd z instrukcją; `triage/source/` pominięty; na Windows uprawnienia nie są sprawdzane i raport to mówi. Poprawka wobec pierwszej wersji: katalogi magazynu nie muszą być 0700 | `inspect::tests::loose_permissions_are_listed_and_restricted_without_touching_contents` |
| DOC-09 | Kopie obok magazynu są wymienione z rozmiarem; kopia indeksu z sesjami lub projektami, których brak w bieżącym indeksie, ma „Keep it for recovery.” | `Delete copies` nigdy nie jest zalecane ani wykonywane przez `--fix` i nigdy nie obejmuje kopii z brakującymi rekordami | `repair::tests::fix_never_deletes_copies_and_a_copy_with_missing_sessions_is_kept` |
| DOC-10 | Dziennik `sessions/<id>.log` bez wpisu w indeksie jest liczony; gdy kopia indeksu zawiera rekord tej sesji, `Restore sessions` dopisuje ten rekord bez zmiany bajtów (po kopii `index.log.pre-repair`); w oknie przez `Store::save_session` | Rekord nowszej wersji i rekord sesji prywatnej nie są przywracane (raport mówi dlaczego); sesja bez rekordu w żadnej kopii jest tylko zgłaszana, jej dziennik zostaje; `Restore sessions` nigdy nie jest zalecane, bo może przywrócić sesję usuniętą tuż przed awarią | `repair::tests::an_orphan_transcript_is_restored_from_the_copy_that_names_it` |
| DOC-11 | Bez terminala i bez `--fix`: raport i „Run in a terminal to choose repairs, or pass --fix for the recommended ones.”, nic się nie zmienia; `--fix` wykonuje tylko zalecane; tryb interaktywny: Enter = zalecane, numery, `n` lub koniec wejścia = nic | „Nothing to repair.”, „No recommended repairs; nothing changed.”, „No repairs selected; nothing changed.”; zły argument: usage na stderr i kod 2; `--help` kod 0 | `cli::tests::*` |
| DOC-12 | `--no-session`: doctor nigdy nie zapisuje niczego o sesji prywatnej, nie przywraca jej i nie tworzy dzienników CLI; `~/.agents/sessions` czyta tylko do raportu | Wpisy z poleceniem `agent serve --no-session`, które zapisała starsza wersja, są tylko zgłaszane | `repair::tests::private_sessions_are_never_restored_or_written` |
| DOC-13 | Odczyt starszych danych: wydana próbka `ade/tests/fixtures/store/0.1.123` przechodzi kontrolę bez błędów i nowszych rekordów; dzienniki CLI są tylko liczone (pliki, bajty, końcówka bez znaku nowej linii), bo ich wpisy odtwarza samo CLI (poprawka: bez osobnej listy typów wpisów, której doctor nie utrzymałby w zgodzie z CLI) | Próbka kopiowana do katalogu tymczasowego dostaje tryb 0600, więc nie ma zgłoszeń uprawnień | `inspect::tests::the_released_store_fixture_reads_clean` |
| DOC-14 | Okno uruchamia istniejące `agent doctor [--provider p]` na żądanie i pokazuje każdą linię `OK`/`FAIL`, kod wyjścia i podsumowanie z stderr | „No saved account. Use /login.” jako informacja; dostawca spoza listy CLI odrzucony przed uruchomieniem procesu (lista sprawdzana testem z `cli/src/api/models.rs`); brak CLI: „Install Agent CLI on PATH, then check again.”; limit 60 s z zabiciem procesu; nigdy samoczynnie | `accounts::tests::*` (atrapa `agent`), `doctor-model.test.ts` |
| DOC-15 | Ustawienia → Diagnostics → „Database”: podsumowanie, problemy, naprawy możliwe w oknie z potwierdzeniem i odświeżeniem raportu; dla pozostałych dokładne polecenie i „Copy command” | Okno nie wykonuje napraw, które wymagają zamkniętego magazynu | `doctor-settings.test.tsx`, `ade/web/e2e/doctor.e2e.ts` |
| DOC-16 (dopisane w trakcie) | Plik lub katalog magazynu, do którego Agent pisze, a którego właściciel nie może zapisać (`index.log`, `settings.json`, `schedules.json`, `sessions/*.log`, `editor-drafts/*.json`, katalog magazynu, `sessions/`, `blobs/`, `editor-drafts/`), to błąd z poleceniem `chmod u+w` / `u+wx`; doctor go nie naprawia, bo naprawy tylko odbierają dostęp | Załącznik w `blobs/` tylko do odczytu jest w porządku (zapisywany raz); bez takiego zgłoszenia doctor mówił „Nothing to repair.”, a Agent nie startował na `index.log` 0400 | `inspect::tests::store_files_agent_cannot_write_are_reported_and_left_alone` |
| DOC-17 (dopisane w trakcie) | Każda blokada doctora (`index.log` przez cały przebieg, dziennik sesji, nowy plik przed podmianą) jest zwalniana jawnie przy zakończeniu, nie tylko zamknięciem deskryptora | Proces uruchomiony w tym czasie przez inny wątek może trzymać kopię deskryptora; bez jawnego zwolnienia `Store::open` zaraz po naprawie dostawał „Cannot lock … would block” (tak samo opisuje to `ade_core::store::Exclusive`) | `repair::tests::reclaim_drops_only_superseded_records_and_store_open_sees_the_same_state` (5 przebiegów × 2 formy crate'a, 8 wątków) |

Stan sprzed zmiany (rewizja `5361bbe1` ze zmianami roboczymi, 20.12.2026): `ade/tauri/src/doctor*` i
`ade/web/src/doctor-*` nie istnieją. `ade-tauri doctor` trafia do `os::from_args` i otwiera katalog `./doctor` jako
projekt. Uszkodzony `settings.json`, `schedules.json`, `policy.json` albo nieznany format `index.log` kończy start
okna komunikatem `ade: …` i kodem 1, bez wskazania naprawy. Końcówkę dziennika obcina tylko `Log::open` przy
otwarciu, a osierocone dzienniki i kopie nie są nigdzie raportowane. `agent doctor [--provider p]` działa wyłącznie
w terminalu (`plans/ade-t3-evidence/cli-help.md`).

## Wynik

Wszystko na Studio w `/tmp/ade-t3-6517-doctor-S7fUck`: klon lustra przez `cp -cR`, `RUSTUP_TOOLCHAIN=1.100.1`,
`CARGO_BUILD_JOBS=2`, własny `target`, `HOME=$S/home`, a testy tworzą magazyny w katalogach tymczasowych. Logi leżą
tam pod nazwami z kolumny „Log”. Pliki z ostatniego przebiegu mają te same SHA-1 co drzewo lokalne (20:08).

Pełnego `ade-tauri` nie budowałem, żeby nie dublować CEF. Moduł kompiluje się i testuje w crate'cie
`ade/doctor-harness`, który istnieje tylko w klonie, w dwóch formach. Lib dołącza moje pliki przez `#[path]`. Bin ma
`mod doctor;` przez dowiązania do `ade/tauri/src/doctor.rs` i `doctor/`, czyli te same ścieżki modułów co w
`ade-tauri`, oraz atrapę `tauri` z tym, czego doctor używa (`State`, `AppHandle`, `Manager::state`, `Emitter::emit`,
`async_runtime::spawn_blocking`, makro `command` jako tożsamość) w sygnaturach 3.0.0-alpha.7. Bin sprawdza też, że
przyszłości trzech komend są `Send`. `ade-core`, `specta` i reszta zależności pochodzą z klonu.

| Czas | Log | Polecenie | Wynik |
|---|---|---|---|
| 19:40 | `test1.log` | `cargo test` | czerwony: 3 testy i 3 ostrzeżenia, opis niżej |
| 19:43 | `test2.log`, `test3.log` | `UPDATE_BINDINGS=1 cargo test`, potem sam test bindingów | 35/35; 1/1 |
| 19:47 | `test4.log` | `cargo test` po DOC-16 | 36/36 |
| 19:48 | `fmt1.log` | `rustfmt --check` | różnice w `accounts.rs`, `cli.rs`, `inspect.rs`, `model.rs`, `repair.rs`, `report.rs`, potem sformatowane |
| 19:48 | `clippy1.log`, `clippy2.log` | `cargo clippy --all-targets -- -D warnings` | `type_complexity` w testach `repair`, poprawione przez `type Opened`; potem EXIT 0 |
| 19:49 | `tauri-clippy1.log` | clippy prawdziwego `ade-tauri` w klonie | Cargo zaczął przebudowę `cef-dll-sys`; watchdog przerwał ją po kilku sekundach (zakaz dublowania CEF) |
| 19:51 | `bin1.log`, `clippy3.log` | clippy binu z atrapą `tauri`, potem całego harness | EXIT 0; EXIT 0 |
| 19:52 | `test5.log` | `cargo test` (lib i bin) | lib 36/36, bin 35/36: `reclaim_drops_only_superseded_records_and_store_open_sees_the_same_state` |
| 19:54 | `fmt2.log`, `clippy4.log`, `test6-1.log`…`test6-5.log` | rustfmt, clippy, 5 × `cargo test` | bez różnic; EXIT 0; 5 × (lib 36/36, bin 36/36) |
| 19:58 | `test7.log` | test bindingów po `FindingKind::ReadOnly` | 1/1 |
| 20:01 | `web-test1.log`, `web-lint1.log`, `web-fmt1.log` | vitest, oxlint, `oxfmt --check` | 16/16; 0 ostrzeżeń i 0 błędów; 3 pliki do formatowania, potem sformatowane |
| 20:01, 20:05 | `web-tsc1.log`, `web-tsc2.log` | `tsc --noEmit` | 12 błędów, żaden w plikach doctora |
| 20:09 | `final-*.log` (`final.sh`) | całość na plikach końcowych | `cargo test` lib 36/36 i bin 36/36; clippy `--all-targets -- -D warnings` EXIT 0; `rustfmt --check` EXIT 0; vitest 2 pliki, 16/16; oxlint „Found 0 warnings and 0 errors.” na 7 plikach; oxfmt „All matched files use the correct format.” na 7 plikach; tsc 12 błędów, 0 w plikach doctora |

Testy Rust według modułów: `accounts` 3, `cli` 6, `frames` 5, `index` 2, `inspect` 5, `model` 1, `repair` 13,
`report` 1. Web: `doctor-model.test.ts` 8, `doctor-settings.test.tsx` 8.

Czerwone przebiegi i naprawy:

- `test1.log`, `cli::tests::fix_refuses_while_agent_listens_and_changes_nothing` (`cli.rs:314`). Po zamknięciu
  słuchacza `instance.sock` wciąż przyjmował połączenia, bo kopię gniazda do `exec` trzymał proces uruchomiony w tym
  czasie przez inny test. Test czeka teraz do 5 s (100 × 50 ms), aż `running()` zwróci `None`, i sprawdza, że plik
  gniazda został. Kod doctora bez zmian.
- `test1.log`, `inspect::tests::loose_permissions_are_listed_and_restricted_without_touching_contents`
  (`inspect.rs:671`). Oczekiwania pomijały `triage` 0755, a według umowy z diagnostyką ten katalog ma być 0700.
  Poprawiłem oczekiwanie. Test uruchamia też samą naprawę: „Restricted 5 files and folders; their contents are
  unchanged.”, treść bez zmian, ponowna kontrola bez zgłoszeń. Tryby po naprawie dla `""`, `sessions`,
  `sessions/a.log`, `blobs/x/shot.png`, `traces`, `traces/ade.trace.ndjson`, `triage`,
  `triage/source/repo/README` to 0755, 0755, 0600, 0600, 0700, 0600, 0700, 0644.
- `test1.log`, `model::tests::doctor_bindings_match_the_rust_types` (`model.rs:185`). Bindingi były nieaktualne:
  wygenerowane przez `UPDATE_BINDINGS=1`, potem `oxfmt`, bo generator nie formatuje.
- `test1.log`, ostrzeżenia: nieużyty import `project` w testach `inspect`; `frames::Scan` mniej publiczny niż
  `Index::scan` i `SessionLog::scan`. Elementy `frames` są teraz `pub`, a sam moduł pozostaje prywatny.
- DOC-16 nie ma czerwonego przebiegu w logach. Lukę znalazłem w przeglądzie kodu: `index.log` 0400 dawał „Nothing to
  repair.”, a Agent na takim pliku nie startuje. Kontrolę i test dopisałem razem (`test4.log`).
- `test5.log`, bin, `repair.rs:519`. `Store::open` zaraz po `Reclaim` zwrócił „Cannot lock …/index.log: lock
  acquisition failed because the operation would block. Close the other writer and retry.” Blokady doctora zwalniało
  tylko zamknięcie deskryptora, a jego kopię trzymał proces uruchomiony w tym czasie przez inny test. Naprawa:
  `repair::Lock` z jawnym `unlock()` w `Drop`, tak jak `ade_core::store::Exclusive` (DOC-17). Pięć kolejnych
  przebiegów obu form przeszło bez błędu.

Nie uruchomione tutaj: `ade/web/e2e/doctor.e2e.ts`, bo wymaga zbudowanej aplikacji (`ADE_APP`), a pełny build robi
koordynator. Typy i lint tego pliku przechodzą (tsc, oxlint, oxfmt powyżej).

## API do integracji

Wpięcia poza moimi plikami robi koordynator. Punkty 1–3 są już w drzewie lokalnym (sprawdzone 20:08).

1. `ade/tauri/src/main.rs`: `mod doctor;` i zaraz po `--fake-agent`:
   `if let Some(code) = doctor::cli::run(&args).or_else(|| diagnostics::cli::run(&args)) { std::process::exit(code); }`.
   Musi to stać przed `instance::hand_off`, `login_env`, `log::capture`, `Store::open` i CEF.
   `#[cef_entry_point]` (`tauri-macros-3.0.0-alpha.5/src/cef.rs`) odsyła na bok tylko procesy z `--type=`, więc
   `Agent doctor` nigdy nie ładuje CEF. `run` zwraca `None`, gdy `args[1] != "doctor"`. Kody wyjścia:
   - 0: raport, `--dry-run`, „Nothing to repair.”, nic nie wybrano albo naprawy się udały;
   - 1: brak katalogu domowego, Agent działa przy `--fix` lub w trybie interaktywnym, naprawa przerwana błędem;
   - 2: nieznana opcja (usage na stderr).

   Sam raport z błędami bez `--fix` kończy się kodem 0.
2. `ade/tauri/src/commands.rs`, w `all!`: `doctor::doctor_inspect`, `doctor::doctor_repair`, `doctor::doctor_accounts`.
3. `ade/tauri/capabilities/default.json`: `"allow-doctor-inspect"`, `"allow-doctor-repair"`, `"allow-doctor-accounts"`.
4. Stan i zdarzenia: komendy biorą zarządzany `std::sync::Mutex<ade_core::store::Store>` (`main.rs`,
   `.manage(std::sync::Mutex::new(store))`). `doctor_repair` trzyma ten zamek przez całą naprawę, więc okno w tym
   czasie nie pisze do magazynu. Po przywróceniu sesji emituje `session-progress` z id każdej nowej sesji, a
   `workspace.tsx` odświeża wtedy pasek boczny. Komendy w TS:
   - `doctor_inspect() -> Report`: tylko czyta;
   - `doctor_repair({ repairs: RepairId[] }) -> RepairOutcome { done, lines, error, report }`: naprawy wymagające
     zamkniętego Agenta są odrzucane;
   - `doctor_accounts({ provider: string | null }) -> AccountsReport`: limit 60 s.

   Błędy wracają jako `string`.
5. Bindingi: osobny `ade/web/src/doctor-bindings.ts`, bez zmian we wspólnym `bindings.ts`. Pilnuje go
   `doctor::model::tests::doctor_bindings_match_the_rust_types`, który porównuje treść bez układu i separatorów. Po
   zmianie typów: `UPDATE_BINDINGS=1 cargo test -p ade-tauri doctor_bindings`, potem
   `oxfmt ade/web/src/doctor-bindings.ts`. W lustrze leży wersja nieformatowana (SHA-1 `8da0fde…`); właściwa jest
   lokalna (`2b64ad3…`). Web importuje typy tylko przez `ade/web/src/doctor-ipc.ts` (`doctorInspect`, `doctorRepair`,
   `doctorAccounts`, `DOCTOR_KEY`).
6. Okno, czyli `ade/web/src/settings-page.tsx`. Nie edytowałem go. Propozycja w stylu leniwych sekcji tej strony:

   ```tsx
   const DoctorSettings = lazy(async () => ({ default: (await import("./doctor-settings")).DoctorSettings }));
   // case "diagnostics":
   body = (
     <>
       {view.data ? (
         <SettingsSection title={title} hideTitle>
           <DiagnosticsPane view={view.data} triage={() => void triage()} />
         </SettingsSection>
       ) : (
         reading
       )}
       <Suspense fallback={waiting(t("Checking the store…"))}>
         <DoctorSettings />
       </Suspense>
     </>
   );
   ```

   `DoctorSettings` potrzebuje `QueryClientProvider` aplikacji i sam importuje `./tool-settings.css`. Renderuje
   sekcje `#doctor-database` („Database”), `#doctor-repairs` („Repairs”) i `#doctor-accounts` („Accounts”). Magazyn
   sprawdza raz przy pierwszym pokazaniu i potem tylko na „Check again”. Konta sprawdza tylko na „Check accounts”.
7. E2E na zbudowanej paczce: `cd ade/web && ADE_APP=<plik wykonywalny aplikacji> bun run e2e e2e/doctor.e2e.ts`.
   Test zakłada skrót `ControlOrMeta+Comma`, nawigację „Settings pages” → „Diagnostics” i sekcje z punktu 6.
   Polecenie w oknie ma postać `'<ADE_APP>' doctor` (`cli::command`, na Windows `& "<exe>" doctor`).
8. Bez nowych zależności i bez zmian w `Cargo.toml`. Doctor używa z `ade-core` publicznego API:
   - `store::{Store, SessionMeta, Project, Settings::default, resolve, current_file_len}` oraz metody `Store`:
     `root`, `session`, `sessions`, `save_session`, a w testach `open` i `projects`;
   - `event::Record`, `log::redact`, `policy::{PATH, read}`, `wake::load`, `local_socket::connect`;
   - `agents::attach::{isolated, private_command}`.

   Zmiana któregoś z nich w `ade-core` wymaga przejrzenia `inspect.rs` i `repair.rs`.

## Otwarte problemy

1. `ade/web/e2e/doctor.e2e.ts` nie był uruchomiony, bo wymaga paczki (punkt 7 wyżej).
2. Prawdziwego `ade-tauri` z doctorem nie kompilowałem ani nie testowałem: przebudowa CEF w klonie była zakazana.
   Doctor przeszedł w harness z atrapą `tauri`. Przy integracji trzeba uruchomić:
   - `cargo clippy --all-targets --locked -- -D warnings`;
   - `cargo test -p ade-tauri doctor::` (36 testów);
   - `cargo fmt --check`;
   - `only_local_workspace_windows_can_call_the_registered_commands`, czyli test zgodności `all!` i capabilities.
3. Interfejs nie jest jeszcze zamontowany w `settings-page.tsx` (punkt 6 wyżej). Nowe napisy są tylko po angielsku
   (fallback `t()`). Test pokrycia tłumaczeń nie skanuje plików `doctor-*`.
4. Załączniki: `ipc.rs` zapisuje je przez `std::fs::write` i `create_dir_all`, czyli z trybem 0644 w katalogu 0755
   (przy umask 022). Doctor zgłasza każdy taki plik jako dostępny dla innych, a `Restrict permissions` ustawia
   0600. Każdy nowy załącznik wraca więc do raportu. Lepsza poprawka należy do właściciela `ipc.rs`: zapis z trybem
   0600, jak `store::write_json`.
5. Każde `Agent doctor` przy działającym oknie łączy się na chwilę z `instance.sock`, żeby wykryć okno. Okno zapisuje
   wtedy w logu `ade: a later launch: EOF while parsing a value…` (`ade_core::instance::listen`). To nieszkodliwe.
   `listen` mógłby pomijać puste połączenie, ale to poza moim zakresem.
6. Brakuje odpowiednika „restart and reclaim” z T3: naprawy wymagające zamkniętego Agenta (`Reclaim index space`,
   naprawa `index.log`) okno pokazuje tylko jako polecenie do skopiowania. Okno samo kompaktuje indeks
   (`compact_when_grown`) i obcina końcówki przy `Log::open`, więc te naprawy dotyczą głównie magazynu, którego okno
   nie otworzy.
7. PID działającego okna jest ustalany przez `ps -A -ww -o pid=,args=` tylko na unix. Gdy się nie da, komunikat
   nie podaje procesu.
8. `policy.json` leży pod stałą ścieżką systemową (`ade_core::policy::PATH`). Doctor go zgłasza, ale nie zmienia.
9. Dzienniki CLI (`~/.agents/sessions/*.jsonl`) są tylko liczone, bez sprawdzania wpisów (DOC-13).
10. `editor-drafts/` (szkice edytora w `ade-core`, zmieniane równolegle przez inny wątek) jest sprawdzane tylko pod
    kątem uprawnień i zapisu. Doctor nie czyta treści szkiców i nie szuka osieroconych szkiców.
11. W oknie `Restore sessions` zapisuje rekord przez `Store::save_session`, czyli serializacją bieżącej wersji. W
    terminalu dopisuje bajty rekordu z kopii bez zmian. Oba przypadki robią najpierw kopię `index.log.pre-repair`.
12. Windows: uprawnienia nie są sprawdzane (raport to mówi), test kont e2e jest pomijany na `win32`, a CLI na
    Windows nie było tu uruchamiane (Studio to macOS).
13. `tsc --noEmit` w klonie ma 12 błędów spoza doctora: brak `@zip.js/zip.js`, `dompurify`, `saxes` i `pele/lazy`
    w `node_modules` klonu, `composer.tsx:426` TS2322, `diagnostics-resources.tsx:443` TS4104,
    `file-document-xml.ts:100,103` TS7006.
14. Lustro `/tmp/ade-t3-6517.S7fUck/src` ma moje pliki Rust w wersji końcowej, ale nieformatowany
    `doctor-bindings.ts` i nie ma `doctor-ipc.ts`, `doctor-model*.ts`, `doctor-settings*.tsx` ani
    `e2e/doctor.e2e.ts`. Te pliki trzeba wziąć z drzewa lokalnego.
15. W drzewie lokalnym leżą cudze pliki `ade/core/src/workspace/{job,layout,recover}.rs-E` (15:27, ślad
    `sed -i -E` z BSD). Nie są moje i nie powinny trafić do commita.
