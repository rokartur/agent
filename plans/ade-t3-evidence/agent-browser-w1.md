# Przeglądarka agenta: narzędzia, dostęp i „Take control”

## WEB-11

Wiersz: WEB-11

Data: 2026-12-24

Rewizja: 383ab3af4334d29f843cb4daa9f58c1b94e9c4c8. Kod aplikacji: 020fc7237c7044ee8f35157e16902e3f224509a7. Późniejsze przebiegi: 0e5d347d i 1bd2e805 w CI, 5c428a19 na Studio.

Wynik: przeszedł na macOS i Linuksie, dla sesji lokalnych. Na Windows przeszły narzędzia, dostęp, „Take control” i Claude in Chrome przy wyłączonym dostępie.

Test: `ade/web/e2e/agent-browser.e2e.ts` (osiem testów „WEB-11”), `ade/web/e2e/claude-integration.e2e.ts` (warianty „without agent browser access”), `browser::automation` i `browser::page` w `ade-tauri`, `store::tests` w `ade-core`, `agent-browsers.test.ts`, `browser-agent-strip.test.tsx`, `layout.test.ts`, `panel-tabs.test.ts`, `settings-fields.test.tsx` w `ade/web`.

Paczki, wersja 0.1.138:

- macOS 27.3 arm64 na Mac Studio, `Agent.app` w wersji debug, podpis ad hoc (`scripts/sign-tauri.sh`). SHA-256 pliku `ade-tauri`: `dc771884dbaa7de17fa0c4a200c1e27a47541365839e1e34f611713b6a4d1cad`.
- Ubuntu 24.04 arm64 w kontenerze bez sieci (uid 1000, bez dodatkowych uprawnień, Xvfb), `ADE-linux-aarch64.tar.gz` w wersji release. SHA-256 archiwum: `b3b72334ee1ee5650b13b43df9ff35432adf5a923999185cec82d9b2f6f9e5b3`, pliku `ade-tauri`: `5a86478947edc4f27929a952aad51ca9a47c789d51d58bd300e3387413e9c42a`.

Luka przed zmianą: sesja agenta nie miała żadnych narzędzi przeglądarki (miały je tylko boty), nie było `enableAgentBrowserAccess` ani „Take control”.

Przegląd pierwszej wersji (d3697aa0, paczka macOS `25b6e11a…`) znalazł błędy, które ta rewizja poprawia. Każdy ma swój krok niżej:

- Strona, która stale pisze do konsoli lub odpytuje serwer, mogła zablokować narzędzie i całe okno (krok 3).
- Czynność czekająca na element działała dalej po „Take control” (krok 4).
- „Take control” nie działało, gdy strona pokazywała okno dialogowe (krok 4).
- Agent nie widział karty, którą użytkownik sam otworzył przy rozmowie (krok 5).
- Karty agenta zostawały w panelu po przejściu do innej rozmowy (krok 2).

Kroki i wyniki:

1. „an agent opens, reads, uses, resizes and records a tab the user sees”. Aplikacja uruchamia agenta sesji i podaje mu serwer MCP. Test woła narzędzia przez ten sam serwer: proces `ade-tauri --browser-mcp` z danymi, które dostała sesja. Lista ma dokładnie 14 narzędzi i test używa każdego z nich.
   - `preview_open` otwiera stronę po porcie w pływającym podglądzie nad rozmową. Adres `file:` jest odrzucany.
   - `preview_snapshot` zwraca drzewo z odnośnikami, konsolę, sieć i PNG. Wartości pola hasła w drzewie nie ma.
   - `preview_act`: `click`, `hover`, `type`, `select`, `press`, `drag`, `upload` i `scroll`.
   - Okna `confirm` i `prompt` strony pojawiają się w aplikacji zamiast systemowego alertu. Odpowiada na nie `preview_dialog`.
   - `preview_resize` ustawia iPad mini w poziomie: strona mierzy 1024 × 768, a najechanie i przeciąganie trafiają mimo pomniejszenia.
   - Nagranie jest plikiem WebM o podanym rozmiarze.
   - Karta w tle przyjmuje kliknięcie i daje zrzut w szerokości 1100 punktów, choć jej nie widać.
   - Kartę zamkniętą przez użytkownika agent traci i dostaje o tym komunikat.
   - macOS: 9,3 s. Linux: 20,2 s.
2. „Take control stops the agent until the user releases the tab”. Użytkownik wybiera „Take control” w trakcie działania narzędzia: to wywołanie kończy się błędem o zmianie kontroli. Siedem sprawdzonych narzędzi, które zmieniają kartę, odmawia. `preview_status` i `preview_snapshot` działają. Okno `prompt` strony odpowiada wtedy tylko użytkownik. Po „Release control” dawny odnośnik jest nieaktualny, a nowe kliknięcie działa. Druga sesja nie widzi tej karty i nie może jej użyć. Po przejściu do innej rozmowy karta znika z panelu, a po powrocie jest znowu z przodu. macOS: 5,5 s. Linux: 13,0 s.
3. „a page that logs, polls and throws all the time leaves the tools and the window answering”. Strona stale pisze do konsoli, pobiera zasób i rzuca wyjątki. Dziesięć razy z rzędu odpowiada `preview_status` i samo okno aplikacji, a potem `preview_snapshot` i `preview_navigate`. macOS: 2,7 s. Linux: 4,8 s.
4. „Take control ends an action that waits for the page, and gets past a dialog”. `click`, `type` i `select` czekają na element, którego jeszcze nie ma. Użytkownik wybiera „Take control”, a dopiero potem element się pojawia. Wywołanie kończy się błędem o zmianie kontroli, a strona zostaje bez zmian, także gdy użytkownik od razu oddał kartę. Gdy strona pokazuje okno `prompt`, „Take control” działa, odpowiada użytkownik, a po oddaniu karty wybór pliku znowu trafia do agenta. macOS: 10,9 s. Linux: 14,3 s.
5. „an agent reads the tab the user opened beside it, and acts there only once the user lets it”. Agent widzi kartę użytkownika jako `owner: human`, czyta ją i robi zrzut. `preview_act`, `preview_navigate`, `preview_open` i `preview_evaluate` odmawiają, dopóki użytkownik nie wybierze „Release control”. Zamknąć jej agent nie może. Agent innej rozmowy jej nie widzi, dopóki użytkownik nie otworzy strony przy tamtej rozmowie. macOS: 4,7 s. Linux: 4,6 s.
6. „access turned off keeps a running session's browser and gives the next none, by project too”. Przełącznik „Agent browser access” wyłączono w Ustawieniach. Działająca sesja nadal otwiera strony. Sesja uruchomiona później nie dostaje serwera, a pierwsza nie ma go po ponownym uruchomieniu aplikacji. Włączenie dla jednego projektu przywraca narzędzia tylko w nim, a ustawienie urządzenia zostaje wyłączone. Codex dostaje ten sam serwer przez swoją konfigurację. macOS: 6,3 s. Linux: 6,6 s.
7. „Agent's own CLI session opens a page for its model and has no browser once access is off”. Prawdziwe `agent serve` pokazuje modelowi narzędzie, pyta użytkownika o zgodę („Allow once”), otwiera stronę i przekazuje wynik modelowi. Po wyłączeniu dostępu następna sesja nie ma tych narzędzi. macOS: 8,3 s. Linux: 8,1 s.
8. Claude in Chrome (`claude-integration.e2e.ts`, macOS). Przy włączonym dostępie wykryte rozszerzenie daje `--chrome`. Przy wyłączonym Agent nie dodaje tej opcji. Własne `--chrome` użytkownika nadal działa. Tak samo opisuje to `docs/user/browser.md` w T3 Code. Sześć wariantów: przeszły.

9. „with access off a found Claude in Chrome is not the agent's, and the user's own --chrome still is”. Nowy test, który nie potrzebuje skryptu powłoki, więc może działać także na Windows. Wykryte rozszerzenie przy włączonym dostępie daje agentowi `chrome`. Przy wyłączonym nie daje nic, a własne `--chrome` użytkownika nadal działa. W tych samych sesjach serwer `ade-browser` jest tylko przy włączonym dostępie. Studio: 3 z 3.

### Przebiegi z 2026-12-24

| System | Przebieg | Testy „WEB-11” w `agent-browser.e2e.ts` |
|---|---|---|
| Windows Server 2025 | 51465713445, kod 1bd2e805 | 7 z 7 (bez nowego testu z punktu 9) |
| Ubuntu 24.04 x86-64 | 51427270660, rewizja 0e5d347d | 7 z 7 (bez punktu 9) |
| macOS 26 arm64 | 51427270660, rewizja 0e5d347d | 7 z 7 (bez punktu 9) |
| macOS 27.3 arm64, Studio | gałąź `ade-w5-proof`, kod aplikacji 5c428a19, podpisana paczka debug, `ade-tauri` SHA-256 `30a686679ba394fd4d811f5066e5b454bb28a96cf49284043337aeaef2969948` | 8 z 8 |

- Na Windows w punkcie 6 test kończy się przed częścią o Codexie, bo ten jest skryptem powłoki.
- Punkt 8 (`claude-integration.e2e.ts`) w przebiegu 51427270660: sześć wariantów, w tym oba „without agent browser access”, przeszło na macOS i na Ubuntu. Na Windows cały plik jest pomijany.
- `a_private_a_remote_an_archived_and_a_bots_session_have_no_shared_browser` przeszedł na trzech systemach w przebiegu 51427270660. Sprawdza samą regułę dostępu, nie okno.

Punkt 9 przeszedł na macOS, Ubuntu i Windows w `tauri.yml` 51495962207 (rewizja a63fd238). W tym przebiegu na macOS nie przeszedł test nagrywania karty: nagranie skończyło się, zanim koder oddał pierwszy obraz, i aplikacja zgłosiła błąd. Od 8154153c nagranie czeka na ten obraz do 5 s.

Symulowane: w punktach 1–6 i 9 agent jest skryptem ACP lub app-server, a narzędzia woła test. W punkcie 7 skryptem jest tylko odpowiedź modelu. W punkcie 8 skryptem jest adapter Claude, a rozszerzenie to pusty katalog w profilu testowym. Strony podaje lokalny serwer. Żadne prawdziwe konto nie brało udziału.

Różnice względem T3 Code:

- `t3_preview_list` i `t3_preview_close` nazywają się `agent_preview_list` i `agent_preview_close`. Serwer MCP nazywa się `ade-browser`.
- Karta otwarta przez użytkownika należy do rozmowy, przy której ostatnio otworzył w niej stronę, i zaczyna w rękach użytkownika. Pasek kontroli pojawia się w niej, gdy agent pierwszy raz na nią spojrzy.
- Skrypt, który `preview_evaluate` już uruchomiło na stronie, może się dokończyć po „Take control”.
- Sesje prywatne, zarchiwizowane, zdalne i sesje botów nie dostają tych narzędzi. Zdalne zależą od WEB-01, bot ma własną przeglądarkę.
- Lokatory nie sięgają do ramek z innego źródła. Strony z logowaniem HTTP nie są obsługiwane. `loadError` ma opis bez numeru kodu.

## Stabilność i sąsiednie testy

Wszystko poniżej na paczkach tej rewizji, chyba że napisano inaczej.

- macOS: siedem testów „WEB-11” uruchomiono trzy razy z ostateczną treścią testów, 21 z 21 przeszło. Wcześniej w jednym przebiegu test z punktu 5 nie przeszedł: tytuł karty w stanie aplikacji pojawia się chwilę po tytule strony, a test na to nie czekał. Poprawiono test, nie aplikację.
- macOS, sąsiednie pliki: `browser`, `browser-tabs`, `browser-web` i `terminal-browser` 23 z 23; `bots`, `claude-integration` i `panel-tabs` 39 z 39; `desktop-links` 18 z 18 ([dwa niepowodzenia pierwszego przebiegu](browser-w1.md#web-08) leżały w teście i w sposobie uruchomienia).
- Linux: `agent-browser`, `browser`, `browser-tabs`, `browser-web`, `desktop-links` i `terminal-browser`: 47 przeszło, 1 pominięty (macOS). Pierwsza próba budowania paczki przerwała się z braku pamięci przy limicie 8 GB. Z limitem 10 GB paczka powstała.
- macOS: testy jednostkowe `ade-tauri` 1638, `cargo clippy --all-targets -- -D warnings` i `cargo fmt --check` bez uwag. Vitest: 2931 przeszło, 2 pominięte; typy, lint i format bez uwag.
- Linux: testy jednostkowe (1650) i clippy przeszły na wcześniejszej rewizji ebec83e1. Po poprawkach ich nie powtórzono.
- Paczki macOS w wersji release z poprawkami nie budowano.
- Windows: w tej rundzie niczego nie uruchomiono. Późniejszy przebieg jest [wyżej](#przebiegi-z-2026-12-24).
