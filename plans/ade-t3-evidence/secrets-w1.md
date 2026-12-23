# Sekrety podawane agentowi i klucze zapisane na jednym komputerze

## CHAT-36

Wiersz: CHAT-36

Data: 2026-12-23

Rewizja: d4318139 (gałąź ade-w1-agents, baza d5e2b573), czyste drzewo. ADE 0.1.138, paczka debug Agent.app podpisana skryptem `ade/scripts/sign-tauri.sh`, SHA-256 programu `Contents/MacOS/ade-tauri` `6df0086049c90eda6ff87c1339d03144300019f5454fa6120465c985220c87b9`. CLI 0.1.159, SHA-256 `cc34aa6b3b7b0bc6b0de4227cf92b14e3e251fcaecec0e041810e103f67036bc`. Mac Studio, macOS ARM64. Odniesienie T3 Code 3f4e5a2.

Test: `ade/web/e2e/secret-request.e2e.ts` 4/4 i `ade/web/e2e/delegate-machine.e2e.ts` (test „CHAT-36: a stashed prompt that names a saved key is not restored on another computer”) w spakowanej aplikacji. Vitest `ade/web/src/composer-stash-store.test.ts`. Rust `pasted_keys` i `secret_request` w `ade-tauri`, `cli/tests/serve/lent_tools.rs` w CLI.

Wynik: Na macOS zaliczone wszystkie wymienione testy. Zostaje przebieg na Windows w CI.

Kroki i to, co pokazał przebieg:

1. Agent ACP wywołał `request_secret` z trzema polami. Karta pokazała powód i odnośnik, a pole hasła było zamaskowane. „Save securely” czekało na wymagane pola. Odpowiedź narzędzia miała tylko ścieżki. Po zamknięciu aplikacji hasło było w dokładnie jednym pliku katalogu domowego, tym z `secrets/files` o prawach 0600. Test szuka go w UTF-8 i UTF-16, także w profilu przeglądarki i w logach.
2. „Decline”, upływ czasu i „Stop” dały agentowi trzy różne odpowiedzi. Klucz wklejony do pola wiadomości wypełnił kartę.
3. „Use 1Password” przyjęło odwołanie `op://`. Nieznane odwołanie zostawiło kartę otwartą z błędem i wpisanym tekstem. Poprawne zapisało wartość do pliku, a wartości nie było nigdzie indziej poza atrapą.
4. Sesja `agent serve`, czyli domyślny sposób pracy Agenta w oknie, dostała to samo narzędzie i tę samą kartę. Sekretu nie było w żadnym żądaniu do modelu ani w historii sesji. Wcześniej te sesje nie miały narzędzia.
5. Zmiana komputera: klucz wklejony do wiadomości zapisano przez „Secure key”, a wiadomość z jego plikiem odłożono skrótem Cmd+S. W sesji na drugim komputerze przywrócenie zostało odrzucone z prośbą o ponowne zabezpieczenie klucza, a pole pozostało puste. Po powrocie do pierwszej sesji wiadomość wróciła bez zmian.

Windows: narzędzie odmawiało tam zapisu. Teraz plik powstaje z listą dostępu, która ma jeden wpis, dla właściciela, i niczego nie dziedziczy. Ten kod przeszedł tylko `cargo xwin clippy` dla `x86_64-pc-windows-msvc` w osobnym pakiecie z tymi samymi funkcjami. Nie uruchomiono go. Sprawdzi to w CI test `on_windows_only_the_owner_may_open_a_key_and_its_name_is_plain` (odczyt przez `icacls`) oraz `secret-request.e2e.ts`, który nie pomija już Windows.

Symulowane: model i serwer ACP to skrypty, `op` to program testowy, a drugi komputer to drugi katalog domowy na tym samym Macu z atrapą `tailscale`. Prawdziwego sejfu 1Password nie użyto. Linuksa w tym przebiegu nie sprawdzono, zostaje macierz e2e w `tauri.yml`.

Kontrole na tej samej rewizji: CLI 1157, 134, 3, 1 i 7 testów bez błędów (4 pominięte), Clippy z ostrzeżeniami jako błędami i `cargo fmt --check` bez uwag. Web: 2920 testów Vitest (2 pominięte), TypeScript, oxlint i oxfmt bez błędów.
