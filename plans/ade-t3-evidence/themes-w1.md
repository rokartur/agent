# Motywy publikowane na tym komputerze: pliki, wiersz poleceń i MCP

## CFG-18

Wiersz: CFG-18

Data: 2026-12-23, przebiegi CI dopisane 2026-12-24

Rewizja: commit `6b1ca232` na bazie `d5e2b573`. ADE 0.1.138, `ade-tauri` SHA-256 `7fed977452882ea2aa71386252b0ac3a4716d843ed5951b27ac9a14b3427dc8c`. Podpisana paczka debug na macOS Studio. Odniesienie: T3 Code `3f4e5a2`, `apps/server/src/environmentTheme.ts`, `cli/theme.ts`, `mcp/toolkits/theme/`.

Wynik: zaliczone na macOS, Linuksie i Windows. Motywy leżą w `~/.agents/app/themes/<id>.json`, a wybór w `~/.agents/app/theme.json`. Publikuje je i ustawia polecenie `theme set/clear/show` aplikacji oraz narzędzia `agent_theme_read` i `agent_theme_set` (aliasy `t3_theme_read` i `t3_theme_set`). Otwarte okno przechodzi na nowy motyw od razu. ID trybów i motywów wbudowanych są odrzucane.

Test: Playwright `appearance.e2e.ts` (grupa „CFG-18 themes published for this computer”) i `external-mcp.e2e.ts` (test „CFG-18: an outside agent publishes a theme…”) na paczce, `themes::tests` i `theme_cli::tests` w `ade-tauri`.

| Wymaganie | Co pokazał przebieg |
|---|---|
| `theme set <plik>` | Polecenie z paczki publikuje `sea.json`. Otwarte okno przechodzi na ten motyw i ciemny tryb, choć system jest jasny. Karta motywu ma opis „Published” |
| Tło do 16 MB | Plik `sea.png` o 16 777 216 bajtach dociera do okna w całości i dekoduje się. Bajt więcej i tło znika, a motyw zostaje. Po skróceniu pliku tło wraca |
| Tło na ekranie | Po włączeniu „Allow custom CSS” obraz wypełnia czat, co widać na zrzucie. Wcześniej CSS motywu nie działa, jak w każdym innym motywie |
| `theme show` | Podaje ustawiony motyw i listę opublikowanych, a po `clear` „not set” |
| `theme clear` | Okno zostaje przy motywie, który pokazuje, także po restarcie |
| Wybór osoby | Motyw kliknięty po `set` zostaje po restarcie. Ponowne `set` tego samego motywu znów działa |
| Edycja pliku | Ręczna zmiana `sea.json` od razu zmienia kolory. Zły plik `light.json` jest wymieniony z powodem i nie ukrywa innych motywów |
| Narzędzia MCP | Klient publikuje motyw, okno zmienia kolory, odczyt zwraca ten sam motyw, listę i opis formatu. To samo ID aktualizuje motyw, a `agent` z trybem `light` wraca do domyślnego wyglądu |
| Uprawnienia | Klient tylko do odczytu czyta motywy, a zapis kończy się `capability_denied` |
| Brzegowy: zastrzeżone ID | `system`, `light`, `dark`, `agent`, `grove`, `ocean`, `ember` i `iris` są odrzucane w wierszu poleceń (kod 1) i przez MCP. Nie powstaje plik, a wybór się nie zmienia |

Testy `themes::tests` sprawdzają też limit 32 motywów i 2 MiB, 512 KiB na plik, błędny JSON, dowiązania symboliczne, wycofanie nieudanej publikacji i kolejność równoległych zapisów. `theme_cli::tests` uruchamia polecenia bez działającej aplikacji.

### Przebiegi

- `appearance.e2e.ts`, `pane-appearance.e2e.ts` i `external-mcp.e2e.ts`, port 45450: 66 przeszło, 3 nie, 1 pominięty (publiczny rejestr Open VSX wymaga osobnej zgody). Test CFG-18 w `external-mcp.e2e.ts` przeszedł. Wszystkie trzy niepowodzenia to watchdog Chromium przy zamykaniu aplikacji („Teardown watchdog expired”), opisany w [teardown.md](teardown.md): suwak kontrastu :332, lokalny SVG :131 i CFG-18 :2402, przerwany na drugim restarcie.
- Powtórka tych trzech testów na tej samej paczce, port 45200 i 45450: CFG-18 3 z 3, kontrast 3 z 3, lokalny SVG 2 z 2. Dopiero ta powtórka pokazała kroki po drugim restarcie: motyw po `clear`, ręczną edycję i odrzucony `light.json`.
- Po poprawkach z przeglądu, paczka z drzewa `d204c23f`, `ade-tauri` SHA-256 `ead2456f49464272537363f54d5918adf40f78cd9d3eb4886c9b06e2cfa39045`: test CFG-18 w `appearance.e2e.ts` 1 z 1 i całe `external-mcp.e2e.ts`. Wyniki Rust po poprawkach są w [managed-policy-w1.md](managed-policy-w1.md#cfg-22).
- `cargo test -p ade-tauri --locked`: 1636 przeszło. Vitest: 2928 przeszło, 2 pominięte. Clippy z `-D warnings`, `cargo fmt --check`, typecheck i lint bez uwag.

### Przebiegi w CI

Przebiegi CI. macOS i Linux: `tauri.yml` 51427270660, main `0e5d347d`, paczka release. Windows: 51465713445, gałąź `ade-win-all`, głowa `716dc8eb` z kodem `1bd2e805`. Rust `ade-tauri` na trzech systemach także w 51427270660.

- „CFG-18 themes published for this computer › the command line publishes and sets one in the open window, with a background of 16 MB, and clears it” i „CFG-18: an outside agent publishes a theme, sets it and undoes it; reserved ids and a reader are refused”: przeszły na macOS, Linuksie i Windows.
- „CFG-18 themes published for this computer › a command prints in the Windows console it is typed in”: przeszedł na Windows, w prawdziwej konsoli i na paczce release. Gdzie indziej pominięty.
- `themes::tests` i `theme_cli::tests`: przeszły na macOS, Linuksie i Windows, `a_link_is_neither_read_nor_written_through` na macOS i Linuksie.

### Kroki

1. `bun run tauri build --debug --bundles app -- --locked` i `../scripts/sign-tauri.sh` w `ade/web`.
2. `ADE_APP=<paczka>/Contents/MacOS/ade-tauri ADE_E2E_PORT=45450 bunx playwright test appearance.e2e.ts external-mcp.e2e.ts`.

### Co było symulowane i czego nie sprawdzono

Tło to obraz PNG 1×1 dopełniony zerami do 16 MiB. Klientem MCP był klient testowy, a agentem lokalny agent testowy. Każdy test miał własny, pusty HOME.

Przegląd zauważył, że paczka release na Windows jest programem okienkowym, więc `theme show` w cmd nic by nie wypisało. Od `7cbbea58` polecenie dołącza się do konsoli, z której je wpisano, a wyjście do pliku i potoku zostaje. Prawdziwą konsolę sprawdził w CI test „a command prints in the Windows console it is typed in”.

### Różnice względem T3 Code

- Polecenie należy do aplikacji: `Agent.app/Contents/MacOS/ade-tauri theme …`. Nie czyta `T3CODE_HOME`, bo aplikacja też go nie czyta. Inny katalog podaje `--base-dir`.
- Własny motyw osoby o tym samym ID wygrywa z opublikowanym.
