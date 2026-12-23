# T3-159: aktualizacje Agenta (aplikacja i CLI), dowody i kontrakt integracji

Wzorzec: T3 Code Nightly 0.1.18-nightly.20261220.6517, commit `3f4e5a218213c8885d9fe10f2c4478829385e5fc`
(`apps/desktop/src/updates/*`, `apps/web/src/components/sidebar/SidebarUpdate*.tsx`, `UpdateTrackSwitchDialog`,
`docs/user/updating.md`). Środowisko: Mac Studio (`ssh studio`), Rust 1.100.1, `CARGO_BUILD_JOBS=2`, własne lustro
`/tmp/ade-t3-6517-updates-S7fUck` sklonowane (APFS) z `/tmp/ade-t3-6517.S7fUck/src` o 16:3x, logi w tym katalogu.

## Co odpowiada T3-159, a co nie

| Zachowanie T3 Code | W Agencie | Plik |
|---|---|---|
| Sprawdzanie aktualizacji na kanale, stany checking / up-to-date / available / downloading / downloaded / error | Te same stany plus `verifying`, `installing`, `disabled`; reducer 1:1 z `updateMachine.ts` (błąd sprawdzenia nie kasuje gotowego pobrania, nieudane pobranie wraca do „available”, nieudana instalacja zostawia pobranie) | `ade/tauri/src/updates/state.rs` |
| Pobieranie z wyprzedzeniem, aplikacja działa dalej | Automatyczne sprawdzenie 15 s po starcie i co dobę (limit 60 zapytań/h GitHuba, jak CLI), pobranie w tle; wyłączone dla benchmarków i uruchomień przez CDP | `updates.rs` `run_automatic` |
| Pigułka paska bocznego z notatkami wydania, postępem, „Restart”, odliczaniem i „Later” | `UpdatePill` obok dzwonka; popover z notatkami (5 + licznik pominiętych), paskiem postępu, jedną akcją, odliczaniem 5 s z „Later” / „Restart now” | `ade/web/src/update-pill.tsx` |
| Ustawienia → About: wersja, Update track, Check for Updates | `UpdateSettings`: wersja, kanał (Stable / Pre-release / Off), stan, „Check for updates” | `ade/web/src/update-settings.tsx` |
| `UpdateTrackSwitchDialog`, blokada downgrade'u | Dialog potwierdzenia z opisem skutku; Agent **nigdy** nie instaluje starszej wersji (przejście z pre-release na Stable czeka na nowsze wydanie stabilne) | `update-model.ts` `switchNotice`, `feed.rs` `offer` |
| Ręczna aktualizacja serwera (`Update server`, `t3 update`) | „Update CLI” uruchamia `agent update` (kanał, sprawdzenie SHA-256 i atomowa podmiana należą do CLI), pokazuje wyjście (zredagowane), kod wyjścia, „Stop” | `ade/tauri/src/updates/cli.rs` |
| Odzyskiwanie po nieudanej instalacji, „notAppliedVersion” | Kopia poprzedniej wersji obok aplikacji do czasu potwierdzenia startu przez okno; po 3 startach bez okna Agent sam przywraca poprzednią wersję; komunikat „Restored” / „Not updated” raz | `ade/tauri/src/updates/install.rs` |
| Kanały Stable/Nightly i podpisy T3 | **Własne** kanały Agenta: `update_channel` z `~/.agents/settings.json` (`latest`, `pre-release`, `off`), wspólny z CLI; podpisy Agenta (ADR 0007) | `channel.rs`, `stage.rs`, `manifest.rs` |

Poza tym modułem (do decyzji orkiestratora, nie zrobione tutaj): „Update everything at once” dla wielu maszyn i
aktualizacje dostawców (`SidebarProviderUpdatePill`, `ProviderUpdatesAction`) — dotyczą środowisk i dostawców, nie
mojego obszaru plików; okno odzyskiwania po niekompatybilnej migracji bazy (`DesktopStartupRecovery`) — należy do
magazynu `ade-core`. Wpis T3-159 w `t3-actions.md` nie był zmieniany (nie mój plik); proponowany stan: aplikacja,
kanał i CLI **zweryfikowane na macOS**, pozostałe gałęzie jak niżej.

## Model zaufania (bez osłabień)

- **macOS:** pobrany `Agent.app` przechodzi `codesign --verify --deep --strict -R=<wymaganie>`, gdzie wymaganie to
  `anchor apple generic` + identyfikator **bieżącej** aplikacji (`app.config().identifier`) + certyfikat Developer ID
  zespołu `N529W98U62`, jak w `ade/src/update.rs`. Wersja czytana z podpisanego `Info.plist` musi być nowsza.
  Archiwum z wpisem poza folderem lub z dowiązaniem symbolicznym jest odrzucane przed rozpakowaniem (`zipinfo`).
- **Windows i Linux:** folder `ADE` musi zawierać `update-manifest` i `update-manifest.sig` (64 bajty, Ed25519,
  publiczny klucz z ADR 0007: `n2zNuSqEOQd5Gu/VoIfTiwj7MUd36P7nW1sUSpPBNEI=`). Manifest wymienia każdy plik z
  SHA-256 i rozmiarem; dodatkowy, brakujący, zmieniony plik, dowiązanie, inna platforma lub nie-nowsza wersja = odmowa.
  Nagłówek `agent-update-manifest 1` oddziela ten podpis od podpisu `ade.sig` z gpui (brak powtórzenia podpisu).
- **Źródło:** tylko `https://github.com/rokartur/agent/releases/download/…` (`curl --proto =https --proto-redir =https`),
  rozmiar musi zgadzać się z deklarowanym (≤ 1 GiB). `ADE_UPDATE_FEED_DIR` (bezwzględny folder) podmienia jedynie
  źródło bajtów na potrzeby testów; **klucz i wymaganie Developer ID są wkompilowane i nie dają się nadpisać**
  (w testach Rust zaufanie wstrzykuje się wyłącznie przez `Env` w `#[cfg(test)]`).
  Od 2026-12-23 build debug, i tylko on, przyjmuje podpis testu z `ADE_TEST_UPDATE_SIGNER` (`updates-w1.md`).
- Weryfikacja odbywa się dwa razy: po pobraniu i ponownie tuż przed podmianą (pobranie leży obok aplikacji).
- Żaden krok nie dotyka `~/.agents` poza kluczem `update_channel` (zapis pod blokadą `settings.json.lock`, plik
  prywatny 0600, nieznane klucze zachowane, uszkodzony JSON nie jest nadpisywany) i rekordem
  `~/.agents/app/update-install.json`.

## Kontrakt integracji (do wprowadzenia przez orkiestratora)

Zastosowane i sprawdzone w lustrze skryptem `integrate-updates.py`; poniżej tylko moje fragmenty.

1. **Cargo** — `ade/tauri/Cargo.toml`, `[dependencies]`:
   ```toml
   # The update's manifest digest and Ed25519 signature check (updates/manifest.rs, ADR 0007); already in the tree.
   ring = "0.17"
   ```
   `ring 0.17.14` jest już w `ade/Cargo.lock`; zmiana locka to tylko nowa krawędź `"ring"` w zależnościach
   `ade-tauri` (zrób `cargo update -p ade-tauri --offline` lub jedną kompilację bez `--locked`).
2. **`ade/tauri/src/main.rs`**:
   - `mod updates;` (alfabetycznie po `mod thread;`).
   - Po `log::capture`, a **przed** `Store::open`:
     ```rust
     // Before the store opens and CEF starts: a new version that never opened its window goes back to the last one.
     if bench.is_none() && updates::settle_launch(&root) {
         return;
     }
     ```
   - Przed `tauri::Builder::default()`: `let root_for_updates = root.clone();`
   - W `.setup(move |app| { … })`, zaraz po `let handle = app.handle().clone();`:
     ```rust
     // Automatic checks stay off for benches and for runs driven over CDP: those use ADE_UPDATE_FEED_DIR.
     app.manage(updates::init(&handle, &root_for_updates, bench.is_none() && debugging_port.is_none()));
     ```
3. **`ade/tauri/src/commands.rs`** — do listy `all!`:
   `updates::update_state, updates::update_confirm_launch, updates::update_check, updates::update_download,
   updates::update_cancel, updates::update_install, updates::update_set_channel, updates::update_cli_state,
   updates::update_cli_start, updates::update_cli_cancel`.
4. **`ade/tauri/capabilities/default.json`** — `allow-update-state`, `allow-update-confirm-launch`,
   `allow-update-check`, `allow-update-download`, `allow-update-cancel`, `allow-update-install`,
   `allow-update-set-channel`, `allow-update-cli-state`, `allow-update-cli-start`, `allow-update-cli-cancel`
   (test `only_local_workspace_windows_can_call_the_registered_commands` to sprawdza; okna bez zmian: `main`, `pop-*`).
   Zdarzenia `update-state` i `update-cli` używają istniejącego `core:event:allow-listen`.
5. **Typy TS** — wariant A (sprawdzony): zostaw `ade/web/src/update-bindings.ts` i test
   `updates::tests::update_bindings_match_the_rust_types` (`UPDATE_BINDINGS=1 cargo test -p ade-tauri`), dopisz
   `"src/update-bindings.ts"` do `ignorePatterns` w `ade/web/.oxfmtrc.json` (jak `src/bindings.ts`). Wariant B: dopisz
   `.register::<crate::updates::UpdateState>().register::<crate::updates::CliUpdate>().register::<crate::updates::Channel>()`
   w `ipc.rs` `bindings_match_the_rust_types`, usuń mój test bindings i `update-bindings.ts`, zmień import w
   `update-ipc.ts` na `"./bindings"`.
6. **`ade/web/src/sidebar.tsx`** — `import { UpdatePill } from "./update-pill";` i `<UpdatePill />` przed `<Bell … />`
   w `session-actions` stopki. Montaż pigułki potwierdza start po aktualizacji (`update_confirm_launch`), więc musi
   być zawsze zamontowana w głównym oknie.
7. **`ade/web/src/settings-page.tsx`** — `import { UpdateSettings } from "./update-settings";`, `"About"` na końcu
   `titles`, `{page === "About" && <UpdateSettings />}` w treści; dodaj `"About"` do stron `deviceOnly` (kanał jest
   ustawieniem urządzenia/użytkownika, nie projektu).
8. **Wydanie (bez tego Windows/Linux pozostają bez aktualizacji — bezpiecznie wyłączone, `status: disabled`):**
   zrobione, opis w sekcji „Podpis wydania Windows i Linux” niżej. `package-tauri.sh` z kluczem w
   `ADE_UPDATE_SIGNING_KEY` podpisuje folder `ADE` skryptem `ade/scripts/sign-tauri-update.py` (manifest, podpis,
   sprawdzenie archiwum, na Windows `.zip.sig`), a `tauri.yml` w wydaniu podaje mu sekret `ADE_WINDOWS_SIGNING_KEY`
   i sprawdza archiwum przed wysyłką. Dawny przepis w shellu z OpenSSL zastąpiony; test krzyżowy to teraz
   `manifest::tests::a_folder_signed_by_the_release_script_passes`, który uruchamia prawdziwy skrypt, a porównanie
   z OpenSSL bajt po bajcie jest w `sign-tauri-update_test.py`. ADR 0007 ma uzupełnienie o paczkę CEF i Linux.

Brak nowych zależności npm. Brak zmian w `cli/`.

## Znalezione rozbieżności poza moim obszarem (blokujące wydanie aktualizacji na macOS)

- `ade/tauri/tauri.macos.conf.json` (identyfikator `com.rokartur.agent`) jest usunięty w drzewie roboczym, więc
  paczka macOS ma `com.rokartur.ade`, a `ade/scripts/sign-tauri.sh` na końcu weryfikuje `identifier "com.rokartur.agent"`.
  Updater używa identyfikatora bieżącej aplikacji, więc działa dla każdego z nich, ale **identyfikator kolejnych
  wydań musi być równy identyfikatorowi zainstalowanej wersji**, inaczej aktualizacja zostanie (słusznie) odrzucona.
  Trzeba wybrać jeden i ujednolicić konfigurację oraz `sign-tauri.sh`.
- `cargo fmt --check -p ade-tauri` zgłasza różnice zastane w `ipc.rs:950` i kolejności `mod window;`/`mod usage;`
  w `main.rs`; `bun run lint` 2 ostrzeżenia i `bun run fmt` 31 plików (m.in. `sidebar.tsx`) — wszystkie spoza moich plików.

## Dowody

Przed zmianą (paczka bazowa `/tmp/ade-t3-6517.S7fUck/src/ade/target/release/bundle/macos/Agent.app`, ten sam test):
`e2e-before.log` — 3/3 czerwone: `Command update_state not allowed by ACL`, brak sekcji About.

Po zmianie (lustro, pliki identyczne z repo — sprawdzone `shasum`):

| Kontrola | Wynik | Log |
|---|---|---|
| `rustfmt --check` plików modułu | 0 różnic | `final.log` |
| `cargo clippy -p ade-tauri --all-targets --locked -- -D warnings` (macOS) | czysto | `clippy-final.log` |
| `cargo test -p ade-tauri --locked` | 87/87 (w tym ACL i bindings) | `test-final.log` |
| `cargo test -p ade-tauri --release --locked` | 87/87 (przebieg sprzed ostatnich poprawek samych testów; nie powtórzony) | `test-release.log` |
| Kompilacja + clippy `-D warnings` modułu dla `x86_64-unknown-linux-gnu` (zig cc) i `x86_64-pc-windows-msvc` (typy; `ring` zastąpiony stubem, bo nie buduje się krzyżowo pod MSVC) | czysto | lustro `xcheck/` |
| web: oxlint, oxfmt, `tsc`, `vitest` (całość) | 0/0, czysto, 0, 43 pliki / 461 testów | `final.log` |
| `bun run tauri build --bundles app -- --locked` | OK; `ade-tauri` sha256 `542918a60743759a2755aec83dee39ceebd5fe6b7ec356bd001f304f09ddbdc8` | `build-final.log` |
| `ade/scripts/test-updates.sh` (klon paczki w `/tmp/ade-t3-6517-updates-run.ir8yWf`) | 44 testy Rust modułu, 14 web, wycofanie na prawdziwej binarce 5/5, E2E 5/5, nic nie zostało obok klonu, wersja klonu bez zmian | `test-updates-final.log` |

Scenariusze i testy (stan oczekiwania / sukces / odmowa / błąd / powrót):

- Sukces pełny: `tests::macos::a_signed_newer_release_downloads_installs_and_restarts_with_the_old_version_aside`
  (lokalne źródło, bundle podpisany ad hoc, wymaganie testowe tylko w teście) — kolejność stanów
  Checking → Available → Downloading → Verifying → Downloaded, podmiana, poprzednia wersja jako `.Agent-previous.app`,
  rekord instalacji, zapisane wywołanie restartu, dane użytkownika nietknięte.
- Odmowa złego podpisu: test Rust z produkcyjnym wymaganiem + E2E 1 na prawdziwej paczce (pigułka „Refused”,
  komunikat „Refused the update, its signature is not Agent's … It was deleted; Agent 0.1.138 keeps running.”,
  `update_install` → „No update is downloaded yet.”, brak pozostałości, wersja aplikacji bez zmian).
- Podmiana po pobraniu (TOCTOU): `a_download_changed_before_the_install_is_refused_at_the_install`.
- Przerwanie: anulowanie pobierania i pobranie ucięte (rozmiar ≠ deklarowany) → oferta zostaje, nic nie zostaje na dysku.
- Brak sieci / złe źródło / zajęty krok: `checks_report_offline_feeds_nothing_new_and_busy_steps`, komunikaty curl
  (`curl_failures_say_whether_to_wait_or_retry`).
- Restart niemożliwy do zaplanowania → podmiana cofnięta, pobranie zostaje do ponowienia.
- Bezpieczne wycofanie: `install::tests` (Unix) + krok 3 skryptu na prawdziwej binarce: 4. start bez potwierdzenia
  przywraca poprzednią wersję, przenosi wadliwą do `.Agent-failed-<v>`, loguje przyczynę, dane nietknięte;
  E2E 5: komunikat „Restored” / „Not updated” raz, potem cisza. E2E 4: potwierdzenie startu usuwa kopię.
- Kanał: E2E 2 (UI About → Pre-release → dialog → `settings.json` z zachowanymi kluczami, 0600; Cancel nic nie
  zmienia), testy `channel.rs` (uszkodzony JSON nie jest nadpisywany).
- CLI: E2E 3 (atrapa `agent` w PATH: błąd z kodem 1 i przyczyną, potem sukces 0.1.1 → 0.1.2 z wyjściem),
  testy `cli.rs` (zatrzymanie zabija grupę procesów, zainstalowany CLI bez zmian).
- Manifest Windows/Linux: 6 testów + test krzyżowy z OpenSSL (klucze jednorazowe: `ring::Ed25519KeyPair::generate_pkcs8`
  i `openssl genpkey`, usuwane po teście). Ten wiersz i tabela wyżej są sprzed podpisu wydania: test z OpenSSL
  zastąpił `a_folder_signed_by_the_release_script_passes` (sekcja niżej). Liczba testów modułu się nie zmienia
  (jeden test w miejsce drugiego), ale trzeba je przepuścić ponownie.

## Czego nie dało się sprawdzić (uczciwie)

- **Windows w działaniu:** podmiana po wyjściu przez PowerShell (`install.rs` `relaunch_command`), rozpakowanie
  `tar.exe`, testy `#[cfg(windows)]` — tylko kompilacja typów (ze stubem `ring`), nie uruchomione. Brak maszyny Windows.
- **Linux w działaniu:** testy `#[cfg(all(unix, not(target_os = "macos")))]` (tar, symlink) i ponowne uruchomienie —
  skompilowane i bez ostrzeżeń, nie uruchomione. Po aktualizacji na Linuksie `chrome-sandbox` traci setuid (jak przy
  każdym rozpakowaniu przez użytkownika; Chromium potrzebuje wtedy user namespaces).
- **Prawdziwy podpis Developer ID i prawdziwe wydanie z GitHuba:** celowo nie używane (zakaz kluczy i publikacji);
  ścieżka sukcesu na macOS sprawdzona tylko z wymaganiem testowym w teście jednostkowym.
- **Prawdziwe ponowne uruchomienie nowej wersji** (`open -n` po wyjściu): sprawdzone jako wywołanie zapisane w teście
  i jako ścieżka wycofania (realny `open -n` na atrapie); pełna wymiana działającej aplikacji na nowszą nie była
  wykonana, bo wymagałaby paczki podpisanej Developer ID.
- **Automatyczne sprawdzanie co dobę i pobieranie w tle** — wyłączone pod CDP, więc pokryte tylko testami jednostkowymi
  funkcji (`due`), nie E2E.
- Porównanie wizualne pigułki i sekcji About z T3 Code (zrzuty obok siebie) — nie wykonane w tym zadaniu.

## Podpis wydania Windows i Linux (dokończenie po stronie wydania)

Zakres: `ade/scripts/package-tauri.sh` (zmiany `--target x86_64-pc-windows-msvc` orkiestratora zachowane),
nowy `ade/scripts/sign-tauri-update.py` z testami `sign-tauri-update_test.py`, test interoperacyjności w
`ade/tauri/src/updates/manifest.rs`, kroki publikacji w `.github/workflows/tauri.yml`, uzupełnienie ADR 0007.
Bez prawdziwego klucza, bez publikacji, bez `cargo` po mojej stronie (kompilację i testy Rust robi orkiestrator).

### Oczekiwany efekt (zapisany przed zmianą)

- `package-tauri.sh` z kluczem w `ADE_UPDATE_SIGNING_KEY` (PEM Ed25519; w CI sekret `ADE_WINDOWS_SIGNING_KEY`) na
  Windows (natywnie i krzyżowo) oraz Linuksie: po `strip`, przed spakowaniem, zapisuje w `ADE/` `update-manifest`
  (wersja z `cargo pkgid -p ade-tauri`, czyli `CARGO_PKG_VERSION` aplikacji) i `update-manifest.sig`; pakuje;
  sprawdza gotowe archiwum tak, jak sprawdzi je Agent; na Windows dopisuje dotychczasowy podpis całego ZIP,
  `ADE-windows-x86_64.zip.sig` (ten sam plik i format: 64 bajty Ed25519 tym samym kluczem).
- Podpisuje `sign-tauri-update.py`: Ed25519 z RFC 8032 w samej bibliotece standardowej Pythona (≥ 3.9). Klucz
  dochodzi do niego tylko potokiem; żaden inny proces (`cargo`, `strip`, `7z`/`zip`, `tar`, `tee`, `size.sh`) nie ma
  go w środowisku, nie powstaje plik z kluczem. Skrypt podpisuje wyłącznie kluczem, którego połowa publiczna jest
  równa `RELEASE_KEY` z `manifest.rs` (czyta tę linię z kodu Rust), i sprawdza własny podpis tym kluczem przed zapisem.
- Bez klucza: paczka powstaje jak dotąd (bez manifestu, bez Pythona), a zainstalowana z niej aplikacja się nie
  aktualizuje (`stage::installation`).
- CI, tylko wydanie: brak sekretu przerywa zadania Windows/Linux na starcie; sekret trafia do kroku Package, którego
  powłoka od razu wyjmuje go ze środowiska i przekazuje wyłącznie `package-tauri.sh` (ten przekazuje go tylko
  podpisującemu); przed `upload-artifact` bramka `verify` sprawdza archiwum (manifest i podpis kluczem z Rusta,
  wersja = tag, target, każdy plik, nic ponad, bez dowiązań, a na Windows także `.zip.sig`). Odrzucenie = brak
  wysyłki, więc `tauri-assets` w `release.yml` nie publikuje niczego.
- Test Rust uruchamia prawdziwy skrypt (kopię w drzewie, które ufa kluczowi jednorazowemu) i ocenia wynik
  produkcyjnym `verify_folder`; skrypt z repozytorium odrzuca ten klucz i niczego nie zapisuje.

### Przypadki brzegowe

- Klucz inny niż `RELEASE_KEY`: błąd z obiema połowami publicznymi, nic nie zapisane, archiwum nie powstaje.
- Klucz zaszyfrowany, uszkodzony PEM, inny algorytm (np. X25519), PKCS#8 v2 z niepasującą połową publiczną, pusty
  stdin: błąd bez treści klucza w komunikacie. PKCS#8 v1 (OpenSSL) i v2 (ring, oba tagowania) działają.
- Folder z dowiązaniem, plikiem specjalnym, nazwą nie-UTF-8 lub z `\`, `:`, znakiem sterującym, ponad 10 000 plików:
  odmowa podpisu (Agent odrzuciłby taką aktualizację u każdego użytkownika).
- Ponowny przebieg: istniejący `update-manifest` jest nadpisywany; gdy jest dowiązaniem lub katalogiem, odmowa.
- Archiwum: brak manifestu lub podpisu (paczka „deweloperska” w wydaniu), podpis innym kluczem, plik dodany,
  usunięty lub zmieniony, drugi wpis obok `ADE`, `..` lub ścieżka bezwzględna, dowiązanie, zła wersja lub target:
  bramka odrzuca.
- Testy E2E uruchamiają aplikację z `dist/tauri/ADE` dopiero po spakowaniu, więc pliki, które zapisze test, nie
  trafiają do wysyłanego archiwum.
- Windows bez działającego `python3` (alias Sklepu): używany jest `python`.
- Skrypt w bash 3.2 (macOS, budowa krzyżowa) i 5.x (CI).
- Nazwa w archiwum ZIP spoza ASCII bez flagi UTF-8 (bit 11): bramka odrzuca. Tar z Windows czyta taką nazwę w stronie
  kodowej maszyny, więc plik rozpakowałby się pod inną nazwą i Agent odrzuciłby pobranie dopiero u użytkownika.
  Sprawdzone na Studio: Info-ZIP 3.0 z macOS nie ustawia tej flagi ani w locale C, ani UTF-8; paczka CEF ma same nazwy
  ASCII, więc to dotyczy tylko testów i przyszłych plików.
- `bash -x package-tauri.sh` z kluczem: śledzenie wyłączone, zanim skrypt dotknie klucza, więc ślad go nie wypisze.

### Co powstało

| Plik | Zmiana |
|---|---|
| `ade/scripts/sign-tauri-update.py` | Nowy. `sign FOLDER --version --target` (klucz na stdin), `sign-file FILE` (pisze `FILE.sig`), `verify PACKAGE [--version] [--target] [--detached SIG]` (folder, `.zip`, `.tar.gz`, jak Agent), `release-key`. Tylko biblioteka standardowa, Python ≥ 3.9. |
| `ade/scripts/sign-tauri-update_test.py` | Nowy, 27 testów: wektory RFC 8032 (TEST 1, 2, 3, 1024, SHA(abc)), zgodność z OpenSSL bajt po bajcie (6 kluczy, do 3 MiB), PKCS#8 v1 i v2 w obu tagowaniach, odmowy bez echa klucza, reguły ścieżek, archiwa, `package-tauri.sh` na atrapie budowy (Linux, Windows krzyżowo, Git Bash z samym `python`) z podkładkami w `PATH`, które zapisują środowisko każdego programu. |
| `ade/scripts/package-tauri.sh` | Klucz zdejmowany ze środowiska i ze śledzenia na samym początku; z kluczem: `sign`, archiwum, `verify` (przy odmowie archiwum jest usuwane), na Windows `sign-file`. Zmiany `--target x86_64-pc-windows-msvc` orkiestratora bez zmian. Bez klucza: bez Pythona i bez `cargo pkgid`, wynik jak dotąd. |
| `ade/tauri/src/updates/manifest.rs` | `a_folder_signed_by_the_release_recipe_with_openssl_passes` zastąpiony przez `a_folder_signed_by_the_release_script_passes`; komentarze do `RELEASE_KEY` i modułu. Kod produkcyjny bez zmian. |
| `.github/workflows/tauri.yml` | Krok „Update signing key is set” (wydanie, Windows/Linux, widzi tylko `true`/`false`); sekret tylko w kroku Package, przekazany wyłącznie `package-tauri.sh`; usunięty krok OpenSSL z plikiem PEM w `$RUNNER_TEMP`; bramka „Package carries its signed update manifest” przed `upload-artifact`. |
| `docs/adr/0007-…md` | Uzupełnienie: paczka CEF na Windows i Linux, manifest, podpisujący, bramka, koszty, odrzucone opcje. |

### Dowody (Studio, `/tmp/ade-t3-6517-sign-S7fUck`, bez `cargo`)

Pliki skopiowane do własnego katalogu (te same co w repo); `TMPDIR` w tym katalogu, po testach pusty. Klucze tylko
jednorazowe, generowane w testach; żaden prawdziwy klucz nie był czytany.

| Kontrola | Wynik |
|---|---|
| `ADE_UPDATES_OPENSSL=/opt/homebrew/bin/openssl python3 -I ade/scripts/sign-tauri-update_test.py -v` (Python 3.15.3, OpenSSL 4.1.1) | 27/27, nic pominiętego, 17,7 s |
| to samo przez `/usr/bin/python3` (3.9.6) | 27/27, 21,3 s |
| 6 mutacji podpisującego (S ≥ L, nazwy ZIP bez flagi, brak kontroli brakującego pliku, podpis dowolnym kluczem, dwukropek w ścieżce, manifest bez rozmiaru) | wszystkie wykryte |
| Mutacje `package-tauri.sh` w samych testach: bez `unset` klucz widzi `cargo`; bez `set +x` ślad wypisuje klucz | oba wykryte, oryginał czysty |
| `rustfmt --edition 2024 --check tauri/src/updates/manifest.rs` (rustfmt 1.11.0, toolchain 1.100.1, `ade/rustfmt.toml`) | 0 różnic |
| Próba: OpenSSL 4.1.1 czyta PKCS#8 v1, v2 z `[1]` jak ring i v2 z `[1] IMPLICIT` (RFC 8410) jako ten sam klucz | tak |

Nie sprawdzone przeze mnie: kompilacja i testy Rust (zakaz `cargo`), prawdziwe `package-tauri.sh` na prawdziwej
budowie, Windows (Git Bash, 7-Zip, `python` z toolcache) i same kroki CI. Ścieżki Windows i Git Bash przeszły tylko na
atrapie z podkładkami.

### Ryzyko blokujące wydanie (poza moimi plikami): E2E aktualizacji na podpisanej paczce

Paczka z wydania na Linuksie i Windows ma teraz manifest, więc aplikacja z `dist/tauri/ADE` w kroku „First paint and
end to end tests” przestaje być `disabled`, a testy z `ade/web/e2e/updates.e2e.ts` przestają się pomijać.
`installedVersion()` czyta poza macOS plik `VERSION`, którego folder Tauri nie ma, więc dostaje `0.0.0`:

- test 1 (tylko Linux): kanał podaje `0.0.1`, starsze od `CARGO_PKG_VERSION`, więc `update_check` nie da `available`;
- test 4: rekord z `target: "0.0.0"` różni się od uruchomionej wersji, więc Agent mówi „did not take” zamiast
  „Agent updated from 0.0.1 to …”;
- test 5: komunikat podaje `env.current` (np. 0.1.150), a test oczekuje `0.0.0`.

Każde wydanie padnie więc na Linuksie i Windows w kroku E2E, a `tauri-assets` nie opublikuje niczego. Poprawka dla
właściciela pliku: poza macOS czytać wersję z `update-manifest`, np.

```ts
const manifest = join(app, "update-manifest");
return existsSync(manifest) ? /^version (.+)$/m.exec(readFileSync(manifest, "utf8"))![1]! : "0.0.0";
```

Nazwa kopii `.Agent-previous.app` w `record()` nie przeszkadza: `install.rs` usuwa `record.backup` z rekordu. Testy
na podpisanej paczce sprawdzą wtedy w CI odmowę niepodpisanej aktualizacji na prawdziwej instalacji Linuksa.

### Inne uwagi poza moimi plikami

- `ade/scripts/test-updates.sh`: komentarz kroku 1 („OpenSSL cross-checks the … recipe”) i `ADE_UPDATES_OPENSSL` przy
  `cargo test` są nieaktualne. Test Rust używa teraz `python3` (lub `ADE_UPDATES_PYTHON`). Proponuję dodać krok
  `ADE_UPDATES_OPENSSL=$openssl python3 -I "$ade/scripts/sign-tauri-update_test.py"`.
- CI nie uruchamia `sign-tauri-update_test.py`; w `tauri.yml` zmieniłem tylko kroki publikacji. Proponuję dopisać go do
  kroku Linuksa z `cargo test`. Na każdym przebiegu Linuksa, także poza wydaniem, rdzeń skryptu sprawdza już test Rust.
- `ade/scripts/package-windows.sh` (gpui, `ade.sig`) bez zmian; oba podpisy biorą ten sam sekret, a nagłówek manifestu
  je rozdziela.

### Do sprawdzenia na Studio przez orkiestratora

```sh
cd ade
cargo test -p ade-tauri --locked updates::manifest      # 7 testów, w tym a_folder_signed_by_the_release_script_passes;
                                                       # potrzebny python3 ≥ 3.9 w PATH albo ADE_UPDATES_PYTHON=/opt/homebrew/bin/python3
cargo test -p ade-tauri --locked updates::               # cały moduł, potem --release jak w CI
cargo clippy -p ade-tauri --all-targets --locked -- -D warnings
cargo fmt --check -p ade-tauri                           # zastane różnice w ipc.rs/main.rs opisane wyżej
ADE_UPDATES_OPENSSL=/opt/homebrew/bin/openssl python3 -I scripts/sign-tauri-update_test.py -v
scripts/package-tauri.sh --target x86_64-pc-windows-msvc # po budowie cargo-xwin: bez klucza jak dotąd, bez .zip.sig
python3 scripts/sign-tauri-update.py verify dist/tauri/ADE-windows-x86_64.zip
                                                       # oczekiwane: kod 1, „holds no update-manifest” (bramka łapie paczkę bez podpisu)
actionlint ../.github/workflows/tauri.yml                # jeśli jest
```

Prawdziwy podpis da się wykonać tylko w wydaniu z sekretem: skrypt odrzuca każdy klucz poza `RELEASE_KEY`.
Pełną ścieżkę na atrapie budowy sprawdza `PackageScriptTest`.
