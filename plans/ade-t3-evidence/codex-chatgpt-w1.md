# Połączenie Codex z kontem ChatGPT zamiast paska limitów

## AGT-04

Wiersz: AGT-04

Data: 2026-12-23, przebiegi CI dopisane 2026-12-24

Rewizja: 5fa61f17 (gałąź ade-w1-agents, baza d5e2b573), czyste drzewo. ADE 0.1.138, paczka debug Agent.app podpisana skryptem `ade/scripts/sign-tauri.sh`, SHA-256 programu `Contents/MacOS/ade-tauri` `2b1598e8f09167d9d201f250dd2cf8534133a2fb82bd128e80dc7558c87b4cb6`. CLI 0.1.159, SHA-256 `570a1b618dc884d7062e920a20f440865acf37297af4e9f6ca1fe4fed6e71a7e`. Mac Studio, macOS 27.3 ARM64. Odniesienie T3 Code 3f4e5a2.

Test: `ade/web/e2e/codex-chatgpt.e2e.ts` 2/2 w spakowanej aplikacji. Rust w `ade-tauri`: `providers::failover::tests::a_codex_thread_follows_its_accounts_chatgpt_connection_and_shows_no_windows_there`, `a_switch_of_the_agent_is_no_change_of_the_codex_login` i `a_thread_from_before_the_mark_stays_on_the_login_that_holds_it`. Rust w `ade-core`: testy `agents::codex`.

W pliku e2e po zbudowaniu paczki poprawiono tylko sam test: selektor banera, kolejność oczekiwań i atrapę, która brała historię za nowe polecenie. Po poprawkach oba testy przeszły dwa razy z rzędu. Aplikacja jest z podanej rewizji.

Wynik: Na macOS zaliczone oba testy AGT-04 i wymienione testy Rust. Testy Rust zaliczone w CI na macOS, Linuksie i Windows. Na Linuksie drugi test e2e nie przeszedł i wykrył błąd aplikacji, poprawiony w `d914cfc8`. Z tą poprawką oba testy przeszły na Linuksie i macOS w `tauri.yml` 51495962207 (rewizja a63fd238).

Kroki i to, co pokazał przebieg:

1. „Connect a ChatGPT account instead” uruchomiło logowanie urządzenia w osobnym `CODEX_HOME`. Anulowanie i brak potwierdzenia konta zostawiły login CLI bez zmian. Po potwierdzeniu strona dostawcy pokazała „Manage usage” i „Use existing CLI”.
2. Na loginie CLI menu miało Standard, Fast i Ultrafast, panel wątku pokazał limit sesji i tygodnia, a strona Usage → Limits dwa paski.
3. Po przejściu na ChatGPT ten sam wątek odpowiedział z drugiego loginu i dostał dotychczasową historię. Zniknął wybór szybkości i paski w panelu wątku, na stronie Usage i w banerze limitu. W ich miejscu były napisy „Using ChatGPT plan” albo „ChatGPT shared usage” i „Manage usage”: w panelu wątku, w menu modeli, na stronie Usage i w banerze. Każdy z tych przycisków i ten na stronie dostawcy otworzył `https://chatgpt.com/#settings/Usage`.
4. Wyczerpany plan pokazał baner bez paska. Baner zniknął po następnej udanej odpowiedzi.
5. „Use existing CLI” przywróciło wybór szybkości i paski, także na stronie Usage. Historia przeszła z powrotem, a dziennik wątku miał dokładnie dwa przekazania.

Przegląd i przebiegi wykryły trzy błędy, poprawione na tej gałęzi:

- strona Usage → Limits otwarta do 15 s po zmianie loginu pokazywała paski poprzedniego;
- zmiana agenta (na przykład z Claude na Codex) przy włączonym połączeniu dopisywała drugie, fałszywe przekazanie między loginami;
- wątek ChatGPT zapisany przed tą zmianą traciłby po aktualizacji swoją rozmowę w Codex. Teraz o loginie decyduje to, w którym katalogu Codex ma jej plik.

Symulowane: `codex` to skrypt mówiący protokołem app-server, z dwoma oddzielnymi zbiorami rozmów, a przeglądarka to plik z listą adresów. Prawdziwego konta ChatGPT nie użyto. Plik e2e pomija Windows, bo program `codex` jest skryptem POSIX.

Przebiegi CI. macOS i Linux: `tauri.yml` 51427270660, main `0e5d347d`, paczka release. Windows: 51465713445, gałąź `ade-win-all`, głowa `716dc8eb` z kodem `1bd2e805`. Rust `ade-tauri` na trzech systemach także w 51427270660.

- „AGT-04: verify a separate ChatGPT profile, hide paid tiers and switch back to the existing CLI”: przeszedł na macOS i Linuksie, na Windows pominięty.
- „AGT-04: speed options and limit bars give way to Manage usage, and a thread keeps its history across the switch”: przeszedł na macOS, na Linuksie nie (wiersz 247), na Windows pominięty. Baner „Usage limit reached” został po udanej odpowiedzi. Gdy cała tura przychodziła do okna naraz, okno nie zdejmowało minionego limitu. Poprawka i test Vitest są w `d914cfc8`.
- Trzy wymienione testy `providers::failover::tests`: przeszły na macOS, Linuksie i Windows. `agents::codex` w `ade-core`: przeszły na macOS (`ade.yml` 51427270668).

Nie sprawdzono: połączenia ChatGPT w oknie na Windows, bo atrapa `codex` jest skryptem POSIX.

Kontrole na rewizji z nagłówka: CLI 1157, 135, 3, 1 i 7 testów bez błędów (4 pominięte), `ade-tauri` 1632 bez błędów, `ade-core` 550 bez błędów, 6 pominiętych i 1 nieudany: `the_installed_codex_prints_the_committed_schema`, bo na Studio zainstalowano nowszego Codeksa 0.180.0 niż zapisany schemat. Tego schematu ta gałąź nie zmienia, a w CI bez Codeksa test niczego nie porównuje. Clippy z ostrzeżeniami jako błędami i `cargo fmt --check` bez uwag w obu projektach. Web: 2921 testów Vitest (2 pominięte), TypeScript, oxlint i oxfmt bez błędów.
