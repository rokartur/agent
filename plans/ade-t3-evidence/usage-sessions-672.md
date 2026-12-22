# Zużycie i obsługa sesji w paczce macOS arm64

Wiersze: USE-01, USE-02, USE-10, USE-11, SESO-05, SESO-08, SESO-09

Data: 2026-12-21

Rewizja: ADE 0.1.138, Agent CLI 0.1.142. Kopia nav51 na Studio z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami w transkrypcie, odczycie limitów, wyliczaniu oszczędności i skrótach strony Usage. Archiwum `ADE-macos-arm64.zip` ma SHA-256 `74ac354da8f6cb52e78e7c2ebb6fcaf1bad115c2f40072a6dd6c9ba466b774da`, plik wykonywalny ADE `5c74a27b5a4f5f5588f38f3c613f59a825c9418afdb7667e33d4ac7fbd5dff80`, CLI `63aea3db73111062513e0582b1e65c523f6443019713c5a293af27e5dcf0d617`.

Test: Playwright na Mac Studio z osobnym HOME dla każdego przypadku. W katalogu `/tmp/ade-663-ui` użyto `ade/dist/tauri/Agent.app/Contents/MacOS/ade-tauri` i `cli/target/debug/agent`. Konta i dzienniki są testowe. Zewnętrzni dostawcy nie otrzymali zapytań.

Wynik: [Usage](../../ade/web/e2e/usage.e2e.ts) 25/25 w 56,1 s w `usage-all.log`. Testy modułu Rust 55/55 w `rust-final.log`. Testy frontendu 2624 zaliczone i 2 pominięte w `all-unit-final.log`. Poniższe próby sesji również przeszły.

## Zużycie

- USE-01. Cmd+U otworzyło stronę. C, T i L wybrały kolejno koszt, tokeny i limity. Cmd+Shift+1 i 2, następnie Cmd+Option+3 i 4 wybrały 24 godziny oraz 7, 30 i 90 dni. Przy opłacie 2 USD i siedmiu tokenach z pamięci podręcznej bez stawek pole oszczędności pokazało Unavailable. Test modelu obejmuje też łączenie znanych i nieznanych stawek.
- USE-02. Przed decyzją aplikacja nie odczytała historii Claude Code ani Codex. Zgoda na jedno źródło przetrwała restart. Odmowa dla obu pozostawiła lokalne wyniki. Cofnięcie i ponowne udzielenie zgody w Usage access zmieniło widoczne dane.
- USE-10. Żądania tego samego modelu z obu stron lokalnej północy trafiły do osobnych dni z kosztami 0,31 i 0,22 USD oraz ośmioma i pięcioma tokenami z pamięci podręcznej. Drugi model bez ceny zachował liczbę tokenów i licznik nieznanych kosztów. Próba ekranu potwierdziła sumę częściową ≥ 3,38 USD i oddzielny opis 4000 tokenów bez ceny.
- USE-11. Po odebraniu praw odczytu pliku sesji i odświeżeniu pozostał wynik 42% oraz komunikat „Nothing was changed. Refresh to try again.”. Po przywróceniu praw zawartość pliku była identyczna. Retry usunęło ostrzeżenie. Pierwsza próba szukała niewłaściwej roli dostępności. Końcowy test sprawdza widoczny tekst po ponowieniach odczytu.

## Otwarcie sesji

- SESO-05. W `legacy.log` 3/3. [Próby serwera](../../ade/web/e2e/serve.e2e.ts) objęły start, wybór modelu i cofnięcie zmian w pliku. Przekaźnik usunął z odpowiedzi powitalnej możliwość session_controls. Próby zmiany modelu, cofnięcia, czyszczenia i podniesienia uprawnień zostały odrzucone. Pozostały jedna sesja z pierwotnym ID, jej historia i jedno wywołanie modelu.
- SESO-08. W `legacy.log` utworzenie projektu i zapis po zgodzie w wybranym folderze. W `adapters.log` sprawdzono wznowienie ACP po restarcie. Próba zmiany agenta czekała na przycisk szerokiego okna. Po uwzględnieniu menu wąskiego okna w [teście wątku](../../ade/web/e2e/thread.e2e.ts) ponowienie w `picker.log` przeszło. W `standalone.log` 2/2. Testowy adapter Codex otrzymał thread/resume z poprzednim ID i excludeTurns, bez thread/start. Po restarcie każda wiadomość wystąpiła raz. [Nieudane przygotowanie drzewa](../../ade/web/e2e/side-chat-ui.e2e.ts) w `setup.log` pokazało tekst skryptu i kod 3. Zachowano historię i pliki.
- SESO-09. W `remote.log` 1/1. Przed wyborem hosta aplikacja wywołała tylko `agent connect --sessions`. Po wyborze ponowiła listowanie z `--on orchard`. Odmowa pozostawiła indeks bez zmian i nie uruchomiła lokalnej sesji. Ponowienie użyło `connect --on orchard --session … --cwd /srv/orchard` i odtworzyło wcześniejszą odpowiedź. Test zastępuje transport sieciowy lokalnym gniazdem działającego CLI. Nie mierzy jakości łącza między maszynami.
