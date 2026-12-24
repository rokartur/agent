# Oficjalne środowisko Antigravity i logowanie kont

## AGT-10

Wiersz: AGT-10

Data: 2026-12-23, przebiegi CI dopisane 2026-12-24

Rewizja: 5fa61f17 (gałąź ade-w1-agents, baza d5e2b573), czyste drzewo. ADE 0.1.138, paczka debug Agent.app podpisana skryptem `ade/scripts/sign-tauri.sh`, SHA-256 programu `Contents/MacOS/ade-tauri` `2b1598e8f09167d9d201f250dd2cf8534133a2fb82bd128e80dc7558c87b4cb6`. CLI 0.1.159, SHA-256 `570a1b618dc884d7062e920a20f440865acf37297af4e9f6ca1fe4fed6e71a7e`. Mac Studio, macOS 27.3 ARM64. Odniesienie T3 Code 3f4e5a2.

Test: `ade/web/e2e/antigravity-real.e2e.ts` 2/2 z `ADE_REAL_ANTIGRAVITY=1` i `ade/web/e2e/antigravity-runtime.e2e.ts` 1/1 w spakowanej aplikacji. Rust: `providers::antigravity::tests` w `ade-tauri`.

Wynik: Na macOS zaliczona pełna instalacja, uruchomienie, usunięcie i ponowna instalacja prawdziwego środowiska. Instalację z atrapą pobierania i usuwanie sprawdzają też testy Rust na macOS, Linuksie i Windows, a usunięcie w oknie e2e na macOS i Linuksie.

Kroki i to, co pokazał przebieg, w jednorazowym katalogu domowym:

1. „Install managed runtime” i „Download and install” pobrały wydanie 1.6.3 z publicznego adresu Google. Aplikacja sprawdziła SHA-512 z manifestu. W katalogu środowiska zostały tylko `agy` i `version`, bez plików tymczasowych.
2. Zainstalowany program zwrócił 1.6.3 na `--version`, a sonda dostawcy tę samą wersję. `codesign` pokazał podpis z TeamIdentifier EQHXZ8M8AV i znacznikiem czasu 22 grudnia 2026.
3. Po wyłączeniu dostawcy „Remove downloaded runtime” usunęło katalog. Dziennik rozmowy był identyczny bajt po bajcie, plik w profilu konta został, a rozmowę dało się otworzyć w oknie.
4. Drugi test usunął środowisko po rozmowie, zainstalował je ponownie i zadał następne pytanie. Do modelu poszło ono razem z pytaniem sprzed usunięcia.

Limit 300 s na całe pobieranie usunięto, bo wolne łącze nie zdążyłoby pobrać 100–300 MB. Teraz pobieranie kończy się po minucie bez postępu.

Symulowane: w drugim teście model Gemini i serwer OAuth to lokalna usługa, a środowisko działało w piaskownicy bez dostępu do sieci. Instalator, program i jego podpis były prawdziwe. Na Windows i Linuksie prawdziwego środowiska nie instalowano. Test z prawdziwym pobieraniem działa tylko na macOS i na żądanie.

Przebiegi CI. macOS i Linux: `tauri.yml` 51427270660, main `0e5d347d`, paczka release. Windows: 51465713445, gałąź `ade-win-all`, głowa `716dc8eb` z kodem `1bd2e805`. Rust `ade-tauri` na trzech systemach także w 51427270660.

- „AGT-10: removing the disabled shared Antigravity runtime preserves conversation and profile”: przeszedł na macOS i Linuksie, na Windows pominięty (atrapa `agy` jest skryptem POSIX). `antigravity-real.e2e.ts` w CI pominięty.
- `providers::antigravity::tests::` `stages_only_the_verified_file_and_discards_failed_downloads`, `release_must_match_origin_platform_and_sha512`, `disabled_removal_only_touches_the_two_runtime_files` i `agent_cli_finds_the_managed_runtime_after_everything_on_path`: przeszły na macOS, Linuksie i Windows. `only_one_regular_archive_member_can_be_installed` przeszedł na macOS i Linuksie. Na Windows go nie ma, bo Google wydaje tam sam plik `.exe`.

Oficjalne CLI z wiersza to ten sam program Google: własny `agy` z PATH albo kopia pobrana przez Agenta. Własny ma pierwszeństwo, co sprawdza ostatni z czterech testów. T3 Code robi tak samo (`AntigravityInstallation.ts`).

Kontrole na rewizji z nagłówka: CLI 1157, 135, 3, 1 i 7 testów bez błędów (4 pominięte), `ade-tauri` 1632 bez błędów, `ade-core` 550 bez błędów, 6 pominiętych i 1 nieudany: `the_installed_codex_prints_the_committed_schema`, bo na Studio zainstalowano nowszego Codeksa 0.180.0 niż zapisany schemat. Tego schematu ta gałąź nie zmienia, a w CI bez Codeksa test niczego nie porównuje. Clippy z ostrzeżeniami jako błędami i `cargo fmt --check` bez uwag w obu projektach. Web: 2921 testów Vitest (2 pominięte), TypeScript, oxlint i oxfmt bez błędów.

## AGT-11

Wiersz: AGT-11

Data: 2026-12-23, przebiegi CI dopisane 2026-12-24

Rewizja: 5fa61f17 (gałąź ade-w1-agents, baza d5e2b573), czyste drzewo. ADE 0.1.138, paczka debug Agent.app podpisana skryptem `ade/scripts/sign-tauri.sh`, SHA-256 programu `Contents/MacOS/ade-tauri` `2b1598e8f09167d9d201f250dd2cf8534133a2fb82bd128e80dc7558c87b4cb6`. CLI 0.1.159, SHA-256 `570a1b618dc884d7062e920a20f440865acf37297af4e9f6ca1fe4fed6e71a7e`. Mac Studio, macOS 27.3 ARM64. Odniesienie T3 Code 3f4e5a2.

Test: `ade/web/e2e/antigravity-auth.e2e.ts` 5/5 testów AGT-11, `ade/web/e2e/agent-accounts.e2e.ts` 5/5 i `ade/web/e2e/antigravity-real.e2e.ts` (drugi test) w spakowanej aplikacji. Rust: `providers::antigravity_auth::tests` w `ade-tauri` i `a_refused_antigravity_method_says_why_without_a_key` w `ade-core`.

Wynik: Na macOS zaliczone wszystkie wymienione testy, bez prawdziwych kont. Testy Rust zaliczone w CI na macOS, Linuksie i Windows, e2e na macOS. Na Linuksie przeszły cztery z pięciu testów e2e. Z poprawką `f8ef0c3e` wszystkie pięć przeszło na Linuksie i macOS w `tauri.yml` 51495962207 (rewizja a63fd238).

Kroki i to, co pokazał przebieg:

1. Klucz Gemini API: konta `red` (Keychain) i `blue` (1Password) oraz konto Vertex z kluczem zadały pytanie lokalnej usłudze, która rozpoznaje pytającego tylko po kluczu. Każde dostało odpowiedź dla swojego konta. W otoczeniu były inne `GEMINI_API_KEY`, `GOOGLE_API_KEY` i `GOOGLE_CLOUD_PROJECT` i żaden nie dotarł do usługi. Kluczy nie było w żadnym pliku `~/.agents`, w ustawieniach zostały same odwołania.
2. Klucz, którego nie da się odczytać, zatrzymał sesję z komunikatem. Usługa nie dostała żadnego żądania, więc klucz z otoczenia nie wszedł w jego miejsce.
3. Google: dwa konta zalogowały się w terminalu osobnymi kodami zdalnymi, każde we własnym katalogu, i każde odpowiadało jako ono samo.
4. Gemini Enterprise zapisało projekt i lokalizację. Niepełna para została odrzucona.
5. Oficjalne środowisko 1.6.3 przeciw lokalnej usłudze: dwa konta z kluczem dostały własne odpowiedzi, Vertex z ADC użył projektu i lokalizacji konta (`projects/orchard/locations/us-central1`), a logowanie Google rozpoczęło prawdziwy przepływ OAuth i poprosiło o kod.

Granica: to wydanie środowiska nie przyjmuje samego klucza API dla Vertex AI. Wątek pokazuje teraz jego powód („Express Mode without project/location is not supported”) zamiast ogólnego błędu.

Symulowane: usługa Google, 1Password i Keychain to lokalne atrapy, a konto usługi ADC nigdy nie istniało. Kodu Google nikt nie wymienił na prawdziwy token i nie użyto żadnego prawdziwego konta. `antigravity-auth.e2e.ts` pomija Windows, bo program testowy jest skryptem POSIX.

Przebiegi CI. macOS i Linux: `tauri.yml` 51427270660, main `0e5d347d`, paczka release. Windows: 51465713445, gałąź `ade-win-all`, głowa `716dc8eb` z kodem `1bd2e805`. Rust `ade-tauri` na trzech systemach także w 51427270660.

- Pięć testów AGT-11 z `antigravity-auth.e2e.ts`: na macOS przeszły wszystkie, na Linuksie cztery, na Windows pominięte.
- „AGT-11: key accounts answer with their own key, never with the ambient one, and no file holds a key” nie przeszedł na Linuksie (wiersz 229, brak „Answer for red”). To błąd testu, nie aplikacji: podstawiał tylko `security` z macOS, a na Linuksie klucz czyta `secret-tool`. Atrapę dodaje `f8ef0c3e`.
- `agent-accounts.e2e.ts`: 5/5 na macOS i Linuksie, na Windows pominięty.
- `providers::antigravity_auth::tests::` `auth_requires_the_selected_reference_and_never_uses_ambient_values`, `google_profiles_have_distinct_settings_and_remote_login_stays_local` i `agent_cli_gets_the_accounts_the_default_first_and_never_a_key`: przeszły na macOS, Linuksie i Windows. `a_refused_antigravity_method_says_why_without_a_key`: przeszedł na macOS (`ade.yml` 51427270668).

Nie sprawdzono: logowania prawdziwym kontem Google, Gemini Enterprise, Gemini API i Vertex AI. Na Windows metody sprawdza tylko Rust.

Kontrole na rewizji z nagłówka: CLI 1157, 135, 3, 1 i 7 testów bez błędów (4 pominięte), `ade-tauri` 1632 bez błędów, `ade-core` 550 bez błędów, 6 pominiętych i 1 nieudany: `the_installed_codex_prints_the_committed_schema`, bo na Studio zainstalowano nowszego Codeksa 0.180.0 niż zapisany schemat. Tego schematu ta gałąź nie zmienia, a w CI bez Codeksa test niczego nie porównuje. Clippy z ostrzeżeniami jako błędami i `cargo fmt --check` bez uwag w obu projektach. Web: 2921 testów Vitest (2 pominięte), TypeScript, oxlint i oxfmt bez błędów.
