# Polecenia dynamiczne w sesji współdzielonej

Wiersze: DYN-01, DYN-03, DYN-05, DYN-06, DYN-07, DYN-09, DYN-11, DYN-12
Data: 2026-12-21
Rewizja: ADE 0.1.138 z 435d0867 i roboczy Agent CLI 0.1.142 ze zmianami obsługi okna, Studio, macOS.
Test: `ade/web/e2e/serve-dynamic.e2e.ts`, `ade/web/e2e/serve.e2e.ts` oraz `ade/web/e2e/serve-panels.e2e.ts`.
Wynik: Osiem testów na bazowym ADE i jeden test na nowej paczce przeszły pomyślnie. Polecenia przeszły przez okno CEF i rzeczywisty proces `agent serve`. Dostawcę modelu zastępuje lokalny serwer HTTP. Każdy przypadek używa odrębnego HOME i projektu.

- DYN-01. Same spacje nie wysyłają tury. Obraz PNG wklejony do pola wiadomości i tekst `/Users/me/a.rs why` docierają razem do dostawcy. Ścieżka pozostaje w historii jako wiadomość. Test „Steer joins” sprawdza także sterowanie po wykonaniu narzędzia, kolejność kolejki i zachowanie szkicu po spóźnionym sterowaniu.
- DYN-05. W ustawieniach Tools utworzono profil, dodano i usunięto źródło `team/fruit` oraz przypisano jedną umiejętność i aktywowano profil. Osobny test porównuje `active_profiles` i listę poleceń drugiego klienta przed włączeniem, po włączeniu oraz po wyłączeniu profilu. Brakujący profil zwraca wskazówkę o `skill_profiles` bez tury i bez zmiany profilu.
- DYN-06. Przed poprawką w czasie tury odmowa zajętej sesji przywracała wpis w edytorze. Po poprawce testowa wtyczka odpowiada przed wznowieniem strumienia modelu. Plik wtyczki rejestruje dokładnie jedno wywołanie `command` z oczekiwanym argumentem. Próba przekazania fikcyjnego klucza zostaje wcześniej odrzucona. Argumentu nie ma w żądaniach modelu, zdarzeniach obserwatora ani w JSONL sesji. Osobny test sprawdza prywatny panel. UsageFleet korzysta nadal z wykonawcy przypisanego do wybranego konta, ten test go nie obejmuje.
- DYN-07. Skrypty osobisty i zaufanego projektu zwracają różne znaczniki z argumentem `31` po rzeczywistej zgodzie w oknie. Test obejmuje również dostępność `deep-research` oraz pominięcie skryptu bez bloku metadanych.
- DYN-09. Wcześniej `STOP PoNyTaIl.` dochodziło do modelu, lecz zapisany poziom nie zmieniał się. Po poprawce obie frazy zatrzymują wyłącznie swój tryb, a `Normal MODE.` wyłącza oba. Dłuższy tekst zawierający frazę nie zmienia trybów. Każdy tekst dociera do modelu.

## Powtórzenie

W `ade/web` na Studio, z `ADE_APP` i `ADE_AGENT_CLI` wskazującymi odpowiednio pliki o sumach SHA-256 `f527f9a47446e4956628e48e18225e94418f7150342bdd750d85a50a6d96cdbc` i `1976e1c63ea125692409ff4926a784308a739c1928e4aa6d61b6ed2e7acb0dc1`, uruchomiono

```sh
bun run e2e e2e/serve-dynamic.e2e.ts e2e/serve.e2e.ts e2e/serve-panels.e2e.ts -g 'DYN-0[15679]|Steer joins|a local plugin panel'
```

W `cli` przeszło 35 testów `cargo test --locked --bin agent -- window:: modes:: turning_a_profile`.

## Uzupełnianie umiejętności

DYN-03. W bazowym ADE po `!echo /orc` menu nadal proponowało umiejętność. Na Studio zbudowana z aktualnym kompozytorem paczka `Next622.app` (SHA-256 pliku `ade-tauri` równe `115467e5d798552193d71ce1e4c74c8ab1ff3930763ac89469885c635ec725d8`) i ten sam roboczy CLI przeszły `bun run e2e e2e/serve-dynamic.e2e.ts -g DYN-03`. Po zwykłym tekście pojawia się wyłącznie umiejętność, po jednym lub dwóch wykrzyknikach i ścieżce nie pojawia się żadna. Tab przenosi polecenie przed argumenty. Dostawca otrzymuje instrukcje i argumenty, a dziennik użycia jeden wpis użytkownika. Próby uruchomienia wyłączonej i nieistniejącej umiejętności zwracają błąd bez dodatkowego wywołania modelu.

## Menu poleceń i argumentów

Data: 2026-12-21
Rewizja: Studio, macOS. SHA-256 pliku `ade-tauri` z `Hooks622.app` wynosi `722fa4b74786b737b8e01a12a9d6a970f8f54d27caadd850a706541534d04c2f`, a CLI `e9d01da088134acd122f5e227202380980dfcd34969ce5669c56dab1958f8f25`.
Test: `bun run e2e e2e/serve-dynamic.e2e.ts -g 'DYN-0|DYN-11|DYN-12: Tab'`. Na Studio robocza kopia pliku testowego miała nazwę `dyn11check.e2e.ts`.
Wynik: Przeszło 10 z 10 przypadków w 1,1 minuty. DYN-11 otwiera listę po `/`, filtruje szablon i uzupełnia go klawiszem Tab. Po spacji za `/ponytail` są widoczne poziomy. Dopisanie `l` i Tab wstawia `/ponytail lite ` bez wykonania. Enter po pełnym `/help` otwiera panel bez wywołania modelu. Osobne przypadki potwierdzają filtrowanie umiejętności (DYN-03), wtyczki (DYN-06) i obu skryptów workflow (DYN-07). Przeszły też kontrole typów, formatowania i lintowania w `ade/web`.

## Wzmianki o plikach

Data: 2026-12-21
Rewizja: Studio, macOS. SHA-256 pliku `ade-tauri` z `Addon622.app` wynosi `cb2b7821e974198eff41c7fc49d0419cccf3fd3a5b849de6a8da880f698b401b`, a CLI `973b1e5b3e01d05675864286b20b80160e20e0a074865520e4056b1a3945911c`.
Test: `ADE_E2E_FD=/opt/homebrew/bin/fd bun run e2e e2e/serve-dynamic.e2e.ts -g DYN-12` w `ade/web`. Zmienna wskazuje plik wykonywalny kopiowany do odizolowanego katalogu testu. Bez niej test pomija kontrolę wyników z `fd`.
Wynik: Przeszły oba przypadki w 15,4 s. W oknie `@pea` znajduje `Pears.md`, `@harvest` znajduje `.harvest`. Tab uzupełnia katalog, menu pozostaje otwarte, a Enter wstawia ścieżkę pliku i spację. Po dodaniu katalogu do zaufanej sesji `@plum` wstawia pełną ścieżkę do `Plum.md`. Po usunięciu katalogu host przestaje ją oferować. W oknie wyświetla się `.git/` po wpisaniu `@.git`. Host nie zwraca go po `@git`, nie udostępnia zawartości `.git/`, prywatnego pliku `.env.local` ani wpisów ignorowanych przez Git. Zapytanie `@NeSTed` zwróciło 50 ścieżek z 80 dostępnych i żadnej z 80 ignorowanych. Uzupełnianie nie wywołało modelu ani nie przesłało treści pliku obserwatorowi.

W `cli` dodatkowo przeszło 37 testów `cargo test --locked --bin agent -- tui::tests::complete:: tui::tests::window:: workspace_files`. Kontrole typów, formatowania i lintowania w `ade/web` również przeszły. CEF zgłosił ostrzeżenia dotyczące rozszerzenia piaskownicy i podpisu lokalnej paczki. Testy sprawdzały zachowanie otwartego okna, bez oceny podpisu wydania.

## Niepełna weryfikacja

DYN-02. Na macOS przeszedł przypadek `bun run e2e e2e/serve-dynamic.e2e.ts -g DYN-02` z poleceniami wpisanymi w terminalu współdzielonej sesji. Trwała tura opóźnia oba polecenia, a po jej zakończeniu w pliku pojawiają się dwa wiersze w kolejności wysyłania. Dostawca widzi wyłącznie znacznik polecenia z pojedynczym wykrzyknikiem. Powtórzenie z plikami w katalogu testowym potwierdziło, że do modelu trafiła treść pierwszego pliku, a zawartość drugiego pozostała lokalna. Tekst poleceń nie zawierał tych znaczników. Wariant Windows wybiera w ustawieniach powłokę `cmd`, lecz nie był uruchamiany. Bezpośrednie wykonywanie poleceń powłoki z pola wiadomości okna pozostaje wyłączone w polityce sesji.
