# Import MCP, wyszukiwanie i nakładki Blood

Wiersze: ENV-08, CMD-59, CMD-60, CMD-61, TOOL-32

Data: 2026-12-21

Rewizja: ADE 0.1.138 Combined622.app, SHA-256 fbc5074269f0cebd47beded73fa02358e844dd2c9bfc556f04ece5516253f69d. CLI 0.1.142, SHA-256 52b6c0fbcd5cabd80f847c9a0034048a8c1943d59b2117792cb348d4958a06a4.

Test: `bun run e2e e2e/serve-search-import.e2e.ts e2e/serve-blood.e2e.ts e2e/browser.e2e.ts` na Studio, log `/tmp/ade-622-47a0/search622.log`.

Wynik: 8/9. Oba importy MCP w oknie CEF, oba przypadki Blood oraz cztery próby przeglądarki przeszły. W obu zakresach z kompozytora wybrano wyłącznie drugi serwer. Przed potwierdzeniem plik nie istniał. Po Enter pojawił się tylko serwer pear. Przełącznik wyszukiwania nie zapisał zmiany, bo lista uprawnień Tauri pomijała nową komendę.

21 grudnia 2026, Studio, macOS 27.3 (26C62), arm64. Testy dotyczą roboczego CLI 0.1.142. Porównanie kopii `cli/src` na Studio z kolejną kopią z drzewa roboczego nie wykazało zmian. Wyniki nie obejmują wydania CLI 0.1.158. Każdy test procesu używa osobnego katalogu domowego i projektu.

## ENV-08

W `ade/web/e2e/serve-blood.e2e.ts` rzeczywisty `agent serve` otrzymuje od lokalnego symulatora modelu wywołanie Grep. Na początku PATH znajduje się katalog testowych nakładek. Skrypt bgrep wypisuje częściowy wynik i zwraca kod 2. Skrypt rg spoza nakładek zapisuje wywołanie i wartość BLOOD_SHIM_OFF. Osobny skrypt rg w katalogu nakładek zwraca rozpoznawalny błędny wynik.

Obie próby przeszły. Bez ustawionej zmiennej dla szukanego wzorca wykonano bgrep i dokładnie raz rg z BLOOD_SHIM_OFF=1. Przy BLOOD_SHIM_OFF=1 od początku wykonano wyłącznie rg, jeden raz. Model dostał tylko wynik rg spoza nakładek. Test pomija niezależne wywołania do uzupełniania nazw plików. Nakładki i odpowiedzi HTTP były symulowane.

## TOOL-32

W Ustawieniach → Tools → Web search przełącznik „Use provider search” zapisuje globalne `native_web_search` pod blokadą pliku CLI. Domyślny stan to włączony, tak samo jak w CLI. `ade/tauri/src/tool_settings/tests/native_web_search.rs` potwierdza odczyt domyślny, zapis obu stanów, zachowanie Code mode i nieznanego pola oraz odmowę nadpisania uszkodzonego pliku. Przed zmianą brakowało pola i funkcji zapisu. Po regeneracji typów Rust 33 testy ustawień i zgodności typów przeszły bez UPDATE_BINDINGS.

Testy CLI potwierdziły podstawianie narzędzia dostawcy dla Anthropic i Codex, oddzielenie odmowy między dostawcami i protokołami oraz pracę modelu w czasie oczekiwania na wyszukiwanie lokalne. Test tła użył lokalnego serwera HTTP. Nie używano kont ani płatnego API.

## CMD-59, CMD-60 i CMD-61

`ade/web/e2e/mcp-import.pw.ts` uruchamia w Chromium komponent SessionReplyDialog z odpowiedziami prawdziwego procesu `agent serve` przez most testowy. Zastępuje IPC Tauri i pole wpisywania komendy. Sprawdza oba zakresy, niestandardowy CODEX_HOME i plik projektu. Przed zmianą w obu zakresach A pozostawiało zero zaznaczeń. Po zmianie oba testy przeszły.

- Klient ograniczony do ask dostaje odmowę bez utworzenia pliku.
- Po otwarciu żaden wpis nie jest zaznaczony. Enter bez zaznaczeń niczego nie zapisuje. A zaznacza oba wpisy i czyści wybór. Strzałka w dół i spacja zaznaczają drugi wpis. Esc zamyka okno bez zapisu.
- Po ponownym otwarciu i wyborze drugiego serwera Enter zapisuje tylko ten wpis w odpowiednim pliku. Dane polecenia serwera nie trafiają do obserwatora sesji. Model nie otrzymuje żadnego żądania.
- Osobne testy CLI sprawdzają zachowanie istniejących wpisów i odwołań do zmiennych, wymaganie zgody po imporcie projektu, prywatność wyboru i odmowę ponownego użycia potwierdzenia. Test nie przenosił rzeczywistych sesji OAuth.

## Powtórzenie

W `cli/` uruchomiono zestaw 11 testów binarnego programu testowego zbudowanego przez Cargo. Wszystkie przeszły. Odpowiada mu polecenie

```sh
cargo test --locked --bin agent -- --test-threads=1 blood_shims web_search disabling_native_search global_import extension_changes_need settings_survive_a_save mcp_import
```

W `ade/` po wygenerowaniu typów uruchomiono

```sh
cargo test -p ade-tauri --locked -- bindings_match_the_rust_types tool_settings
cargo fmt -p ade-tauri --check
```

W `ade/web/` z ADE_AGENT_CLI wskazującym testowany program uruchomiono

```sh
bun run e2e e2e/serve-blood.e2e.ts
bunx playwright test -c e2e/mcp-import.config.ts
bunx tsc --noEmit
```

## Ponowny test TOOL-32

Po dodaniu uprawnienia `allow-tool-settings-set-native-web-search` test ustawień dostawcy w `serve-search-import.e2e.ts` przeszedł na Studio w Hooks622.app (SHA-256 `722fa4b74786b737b8e01a12a9d6a970f8f54d27caadd850a706541534d04c2f`). Przełącznik zapisał ustawienie w pliku CLI i pokazał ten sam stan po ponownym otwarciu Tools. Log `/tmp/ade-622-47a0/checkhooks.log`.
