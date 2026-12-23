# Przeglądarka agenta: narzędzia, dostęp i „Take control”

## WEB-11

Wiersz: WEB-11

Data: 2026-12-23

Rewizja: ebec83e14379e0e50f7d991ed0210f3fe0e53f98. Kod aplikacji: d3697aa005ecf565019cd9313dff6a98d2c4b79d.

Wynik: przeszedł na macOS i Linuksie, dla sesji lokalnych. Windows czeka na CI.

Test: `ade/web/e2e/agent-browser.e2e.ts` (cztery testy „WEB-11”), `ade/web/e2e/claude-integration.e2e.ts` (warianty „without agent browser access”), `browser::automation` i `browser::page` w `ade-tauri`, `store::tests` w `ade-core`, `agent-browsers.test.ts`, `browser-agent-strip.test.tsx`, `layout.test.ts`, `panel-tabs.test.ts`, `settings-fields.test.tsx` w `ade/web`.

Paczki, wersja 0.1.138:

- macOS 27.3 arm64 na Mac Studio, `Agent.app` w wersji debug, podpis ad hoc (`scripts/sign-tauri.sh`). SHA-256 pliku `ade-tauri`: `25b6e11a0a5edd26417c03b403886a76cfc272526633b530664a194f721ff4da`.
- Ubuntu 24.04 arm64 w kontenerze bez sieci (uid 1000, bez dodatkowych uprawnień, Xvfb), `ADE-linux-aarch64.tar.gz` w wersji release. SHA-256 archiwum: `b8fdfa5afb877c10bb3dce9c06de3a361dd5c507fdf284e1194c0a2aa4286ddd`, pliku `ade-tauri`: `33959f212bb5446f8096bfc5b400771579c0adcec66ec710cb5b15effb20cfd1`.

Luka przed zmianą: sesja agenta nie miała żadnych narzędzi przeglądarki (miały je tylko boty), nie było `enableAgentBrowserAccess` ani „Take control”.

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
   - macOS: 10,7 s. Linux: 14,3 s.
2. „Take control stops the agent until the user releases the tab”. Użytkownik wybiera „Take control” w trakcie działania narzędzia: to wywołanie kończy się błędem o zmianie kontroli. Siedem sprawdzonych narzędzi, które zmieniają kartę, odmawia. `preview_status` i `preview_snapshot` działają. Okno `prompt` strony odpowiada wtedy tylko użytkownik. Po „Release control” dawny odnośnik jest nieaktualny, a nowe kliknięcie działa. Druga sesja nie widzi tej karty i nie może jej użyć. macOS: 3,3 s. Linux: 3,8 s.
3. „access turned off keeps a running session's browser and gives the next none, by project too”. Przełącznik „Agent browser access” wyłączono w Ustawieniach. Działająca sesja nadal otwiera strony. Sesja uruchomiona później nie dostaje serwera, a pierwsza nie ma go po ponownym uruchomieniu aplikacji. Włączenie dla jednego projektu przywraca narzędzia tylko w nim, a ustawienie urządzenia zostaje wyłączone. Codex dostaje ten sam serwer przez swoją konfigurację. macOS: 6,0 s. Linux: 5,0 s.
4. „Agent's own CLI session opens a page for its model and has no browser once access is off”. Prawdziwe `agent serve` pokazuje modelowi narzędzie, pyta użytkownika o zgodę („Allow once”), otwiera stronę i przekazuje wynik modelowi. Po wyłączeniu dostępu następna sesja nie ma tych narzędzi. macOS: 8,0 s. Linux: 7,1 s.
5. Claude in Chrome (`claude-integration.e2e.ts`, macOS). Przy włączonym dostępie wykryte rozszerzenie daje `--chrome`. Przy wyłączonym Agent nie dodaje tej opcji. Własne `--chrome` użytkownika nadal działa. Tak samo opisuje to `docs/user/browser.md` w T3 Code. Sześć wariantów: przeszły.

Symulowane: w punktach 1–3 agent jest skryptem ACP lub app-server, a narzędzia woła test. W punkcie 4 skryptem jest tylko odpowiedź modelu. W punkcie 5 skryptem jest adapter Claude, a rozszerzenie to pusty katalog w profilu testowym. Strony podaje lokalny serwer. Żadne prawdziwe konto nie brało udziału.

Różnice względem T3 Code:

- `t3_preview_list` i `t3_preview_close` nazywają się `agent_preview_list` i `agent_preview_close`. Serwer MCP nazywa się `ade-browser`.
- Agent widzi tylko karty swojej sesji.
- Sesje prywatne, zarchiwizowane, zdalne i sesje botów nie dostają tych narzędzi. Zdalne zależą od WEB-01, bot ma własną przeglądarkę.
- Lokatory nie sięgają do ramek z innego źródła. Strony z logowaniem HTTP nie są obsługiwane. `loadError` ma opis bez numeru kodu.

## Stabilność i sąsiednie testy

- macOS: po ostatniej zmianie kodu cztery testy powtórzono pięć razy, 20 z 20 przeszło. W dwóch wcześniejszych przebiegach, przy obciążonym Studiu, po jednym teście skończyło się przez `Teardown watchdog expired` przy zamykaniu ([znany objaw](teardown.md)). Ten błąd zasłania wynik kroków, więc tych dwóch przebiegów nie liczę jako udanych.
- macOS, sąsiednie pliki (`bots`, `browser`, `browser-tabs`, `browser-web`, `panel-tabs`, `terminal-browser`, `devices`, `settings`, `external-mcp`, `desktop-links`, `agent-pull-requests` i inne pasujące do tych nazw): 127 przeszło, 1 pominięty, 3 nie przeszły. Pierwszy to „a page that cannot be reached is tried again where it was” (WEB-03), niestabilny także bez tej zmiany ([opis](browser-w1.md)); powtórzony cztery razy przeszedł cztery razy. Drugi to watchdog w `agent-pull-requests`; powtórzony przeszedł. Trzeci to błędne oczekiwanie w nowym wariancie testu Claude in Chrome, poprawione; powtórzony przeszedł.
- Linux: `agent-browser`, `browser-web`, `browser` i `terminal-browser`: 22 z 22.
- Testy jednostkowe `ade-tauri`: macOS 1636, Linux 1650, wszystkie przeszły. `cargo clippy --all-targets -- -D warnings` bez uwag na obu systemach. Vitest: 2931 przeszło, 2 pominięte.
