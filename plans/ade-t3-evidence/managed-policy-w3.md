# Polityka zarządzana: import cookies, własny kanał wydań i WSL

Uzupełnia [managed-policy-w1.md](managed-policy-w1.md#cfg-23), gdzie jest tabela pozostałych limitów i przebiegi na Linuksie.

Paczka dla obu sekcji: ADE 0.1.138, macOS 27.3 arm64, `Agent.app` w wersji debug, podpis ad hoc, `ade-tauri` SHA-256 `29621c3f200648da03b8d5b19061a6dd88dbabf8280185c94426d7c7c12751ba`. Wersja debug czyta politykę z `ADE_POLICY_FILE`, więc niczego nie zapisano w katalogach systemowych Studia.

## CFG-23

Wiersz: CFG-23
Data: 2026-12-23
Rewizja: commity `aa7371b0` i `9a18b267` na bazie `32d7a042`.
Test: Playwright `managed-policy.e2e.ts` (cały plik), `curl_failures_say_whether_to_wait_or_retry` w `updates::feed`, testy Rust wymienione w [managed-policy-w1.md](managed-policy-w1.md#cfg-23).
Wynik: przeszło. macOS na nowej paczce, Linux w `managed-policy-w1.md` bez dwóch limitów z tabeli niżej.

Limity z tabeli w `managed-policy-w1.md` przeszły ponownie na nowej paczce. Doszły dwa brakujące:

| Limit | Co pokazał przebieg |
|---|---|
| `browserCookieImport: false` | Menu „Add profile” ma „Blank profile” i nieaktywną pozycję „Orchard (https://example.org/help)'s policy does not allow importing browser cookies.”. Lista źródeł wywołana wprost jest pusta i nazywa organizację. Import wywołany wprost kończy się tym samym błędem |
| `updates.feedUrl` | „Check for updates” łączy się przez TLS z serwerem z polityki, nie z GitHub. Gdy ten nie odpowiada, strona pisze „Cannot reach your organization's release feed”. Wcześniej pisała o GitHub |

Przypadki brzegowe wiersza, na tej samej paczce:

- Sesja z zapisanym `full access` przy limicie `ask` kończy się błędem po stronie Rust. Agent testowy nie dostał ani trybu `full-access`, ani wiadomości.
- Agent we własnym terminalu nie startuje przy tym limicie.
- `binaryPath` i `launchArgs` są zablokowane w Rust, a pole „Binary path” jest nieaktywne.
- `local-browser` wpuszcza klienta z `127.0.0.1`, a dodanie innego adresu jest odrzucone.

### Co było symulowane i czego nie sprawdzono

- Serwer własnego kanału zrywa połączenie po pierwszych bajtach TLS. Pobrania wydania z takiego kanału nie uruchomiono. Adresy paczek sprawdza `managed_feed_uses_the_mirror_even_when_the_index_names_github`.
- Agentami były lokalne programy testowe.
- Na Windows test startu w `full access` jest pominięty. Odmowę sprawdza tam `ipc::state`.

## HOST-08

Wiersz: HOST-08
Data: 2026-12-23
Rewizja: commit `aa7371b0` na bazie `32d7a042`, przygotowanie testów Windows w `4ac73cad`.
Test: „HOST-08: a managed computer lists, adds, checks and sets up no WSL distribution” w `managed-policy.e2e.ts`, „HOST-08: a WSL distribution is listed, checked and set up by scripts that run inside it” w `environments.e2e.ts`, `environments::wsl::tests` w `ade-tauri`.
Wynik: odmowa polityki przeszła na macOS, Ubuntu i Windows w `tauri.yml` 51495962207 (rewizja a63fd238). Lista dystrybucji, sprawdzenie i instalacja skryptami działającymi w środku przeszły na Windows Server 2025 z WSL 1 i WSL 2, po 3/3, w `win-check` 51513725113 (testy z d7d359ba, aplikacja z a63fd238). Agent w dystrybucji był atrapą. W tauri.yml oba testy wcześniej nie przeszły: szukały samej nazwy dystrybucji, a wiersz listy łączył ją z wersją. Od d8fa6c66 nazwę i wersję dzieli odstęp, także dla czytnika ekranu.

Drugi serwer w WSL, `set-wsl-distro` i „WSL only” są wyłączone decyzją właściciela z 2026-12-22.

Każda polityka zarządzana wyłącza WSL, tak jak w T3 Code (`apps/desktop/src/wsl/DesktopWslEnvironment.ts`), bo polityka tego komputera nie obowiązuje agenta w dystrybucji. Test instaluje politykę bez żadnego limitu i na paczce macOS pokazuje:

- lista dystrybucji, dodanie dystrybucji i ustawienie jej jako trasy istniejącego środowiska kończą się błędem „Orchard (https://example.org/help) turned WSL off on this computer.”;
- sprawdzenie, instalacja, restart i usunięcie usługi oraz aktualizacja agenta w dystrybucji dodanej wcześniej są odrzucone, zanim powstanie plan;
- `environments.json` zostaje bez zmian;
- w oknie „Add environment” na macOS nie ma karty WSL. Na Windows karta ma pokazać ten sam komunikat i pustą listę.

Czego macOS nie pokaże i co sprawdzi `windows-latest`: prawdziwe `wsl.exe` z dystrybucją z `ADE_TEST_WSL` (`tauri.yml` importuje ją jako WSL 1, a drugą, z `ADE_TEST_WSL2`, próbuje jako WSL 2), jej listę także przy ustawionym `WSL_UTF8`, sprawdzenie i instalację przez skrypty działające w środku oraz komunikat polityki w karcie WSL. Projekt z WSL otwiera „Open WSL folder”, test w `folder-chooser.e2e.ts`. Agent w dystrybucji jest w teście skryptem zastępczym.

Okno pozwala dodać przyciskiem „Add and check” tylko dystrybucję WSL 2. Ten przycisk sprawdza osobny test „HOST-08: a WSL 2 distribution is added by its button, checked and set up”. Jeśli komputer GitHub nie uruchomi maszyny wirtualnej, test jest pominięty, a przebieg pokazuje ostrzeżenie „No WSL 2 distribution”. Bez pierwszej dystrybucji ostrzeżenie „No WSL distribution” wymienia HOST-08. Oba testy wymagają sprawdzenia w dzienniku, że nie zostały pominięte.
