# Ustawienia połączonych komputerów z jednego okna

Data: 2026-12-23 i 2026-12-24

Rewizja: gałąź `ade-w4-settings` z bazy `6fa2a77b`, commity `cf16ff83` (ADR 0010 i dokumentacja), `51ed4b92` (kod), `dbe60e24` (ponowny odczyt komputera, który wrócił) i `85a3302c` (poprawki po przeglądzie). Aplikacja 0.1.138.

macOS arm64 (MacBook), podpisana paczka debug z drzewa równego `85a3302c`, program `ade-tauri` SHA-256 `4bfc5b30b4e1786eb56a947620fe95ede603c6b923c6d72fe42c40e96bd59eb9`. Każdy „komputer” w teście to osobny HOME na tej samej maszynie, połączony kodem przez `127.0.0.1`, jak w `linked-hosts.e2e.ts`.

Test: [`settings-scope.e2e.ts`](../../ade/web/e2e/settings-scope.e2e.ts), [`settings-hosts.test.ts`](../../ade/web/src/settings-hosts.test.ts), [`settings-hosts-view.test.ts`](../../ade/web/src/settings-hosts-view.test.ts), [`settings-fields.test.tsx`](../../ade/web/src/settings-fields.test.tsx), [`settings-start.test.ts`](../../ade/web/src/settings-start.test.ts), testy Rust `linked_hosts::settings::tests` i `linked_hosts::tests`.

## CFG-04

Wiersz: CFG-04

Wynik: zakres „Applying settings for” działa w spakowanej aplikacji na macOS dla wszystkich komputerów, jednego komputera, projektu i checkoutu, razem z przypadkiem brzegowym wiersza.

### Kroki i to, co pokazały

1. Bez połączonych komputerów strona ma dwie zakładki jak dotąd. Po połączeniu zastępuje je jedno menu: „All computers”, komputery, projekty i checkouty.
2. Trzy komputery z różnym `keep_awake`: wiersz pokazuje „Mixed” oraz „This device: On”, „Studio: Off”, „Attic: On”, a kontrolka nie ma wybranej wartości. Wybranie „Off” zapisuje `false` w trzech plikach `settings.json` i pokazuje „Saved on This device, Studio, Attic.”.
3. Projekt „orchard, 2 checkouts” (ten sam zdalny adres repozytorium na dwóch komputerach): zmiana zapisuje się po obu stronach tylko dla projektu. Oba pliki `settings.json` są bajt w bajt takie jak przed zmianą. Wiersz pokazuje „Off, set for this project”. Pole tekstowe, którego projekt nie ustawia, jest puste, a wiersz podaje wartość: „team/, the same on each computer”.
4. Checkout „orchard on Studio”: wiersz ma „Overrides settings.json”, a „Reset to inherited value” przywraca wartość komputera. Zakres projektu pokazuje potem „Mixed”.
5. Prawo do zmiany ustawień. Pole „May change this computer's settings” jest w oknie zaproszenia domyślnie wyłączone. „Stop … from changing settings” odbiera prawo i następna zmiana jest odrzucona. Test Rust sprawdza, że połączenie bez tego prawa, także zapisane przez starszą wersję, nie czyta i nie zmienia ustawień. Drugi wstrzymuje treść żądania, gdy jego nagłówek już przeszedł, i w tym czasie odbiera prawo, unieważnia połączenie albo jego klienta, wyłącza połączone środowiska albo dostęp klientów. W każdym z pięciu przypadków zmiana jest odrzucona, plik nie powstaje, a odczyt niczego nie pokazuje. Przed `85a3302c` zmiana przechodziła z kodem 200.
6. Poziom Auto. Zmienne środowiskowe Studio są zablokowane w oknie z powodem. Te same żądania wysłane z pominięciem okna odrzuca zmieniany komputer: włączenie dostępu agentów do przeglądarki, tryb `full-access`, program agenta i skrypt `setup`. Jego `settings.json` się nie zmienił. Test Rust sprawdza każdy poziom, serwery MCP i klucze spoza listy.
7. Sekrety. Strona pokazuje `TEST_TOKEN=[secret]`, a wartości nie ma w treści strony. Przy poziomie Auto skrypt pokazuje się jako `[secret]`, a serwer MCP tylko z nazwy, i odpowiedź Studio nie zawiera ani skryptu, ani adresu serwera. Pełny dostęp widzi host albo program serwera MCP, bez ścieżki, parametrów i argumentów, oraz skrypt z zamaskowanymi wartościami o nazwach sekretów (test Rust). Tekst wyglądający na sekret jest odrzucany przed wysłaniem i drugi raz przez odbiorcę. Odbiorca nie przyjmuje zmiennych środowiskowych ani skryptów projektu jako gotowej wartości, tylko jako tekst, który sprawdza wpis po wpisie (testy Rust).
8. Polityka zarządzana i walidacja. Zablokowany klucz odrzuca zmianę z nazwą organizacji, a zła wartość daje ten sam błąd co zmiana lokalna (testy Rust).
9. Zmiana na tym urządzeniu. Po odczycie wszystkich komputerów wartość ustawiona w zakresie „This device” (45) jest od razu w wierszu „All computers”: „Mixed”, „This device: 45”, „Studio: 90”. Reset usuwa klucz z obu plików `settings.json`. Reset najpierw czyta ustawienia na nowo, więc nie pomija komputera, na którym klucz ustawiono w międzyczasie.
10. Starsza wersja. Komputer bez tych ścieżek odpowiada 404. Okno mówi, że nie można go stąd zmienić, a połączenie dalej działa (test Rust na zastępczym transporcie).

## CFG-06

Wiersz: CFG-06

Wynik: ustawienia okna i komputera są rozdzielone, przeniesienie działa raz, a komputer offline zachowuje wartości. Sprawdzone w spakowanej aplikacji na macOS.

### Kroki i to, co pokazały

1. Podział: klucz należy do okna, gdy czyta go tylko okno i dotyczy samego okna, a w innym przypadku do komputera. W złym miejscu były `language` i `thread_details`. Są teraz w `localStorage` (`agent.settings.device.v1`) i nie ma ich na liście kluczy dla innych komputerów. `favorite_models`, `enter_sends` i `tool_calls` czyta tylko okno, ale zostają przy komputerze. Powody podaje ADR 0010.
2. Przeniesienie: `settings.json` z `language: polish`, `thread_details: false` i `keep_awake: false` ma po starcie tylko `keep_awake`, a okno jest po polsku. Po ręcznym dopisaniu `language: english` i restarcie okno zostaje po polsku, a klucz znika z pliku. Gdy pamięć okna odrzuca zapis, klucz zostaje w `settings.json` (test jednostkowy).
3. Komputer offline: po zamknięciu Attic zmiana dla wszystkich komputerów daje „Saved on This device, Studio.” i „Not changed on Attic: …”. Attic jest na liście „Computers left out”. Jego plik zachował wartość, także po ponownym starcie. „Try again” tylko odczytuje go ponownie i wiersz pokazuje „Mixed”.

## Wyniki uruchomień

Wszystkie na `85a3302c`. Po tym commicie zmieniły się tylko dwie oczekiwane wartości w `settings-scope.e2e.ts` i ten opis.

- MacBook, paczka jak wyżej: `settings-scope.e2e.ts --repeat-each 3`: 12/12. `settings`, `linked-hosts` i `thread-details`: 21/21.
- Mac Studio pod obciążeniem 40–66, osobna paczka z tego samego drzewa: `settings-scope` 2/4, a `settings`, `linked-hosts` i `thread-details` 20/21. Test kroku 9 oczekiwał złej wartości domyślnej (120 zamiast 30) i jest poprawiony. Dwa pozostałe, pierwszy z `settings-scope` i `HOST-09`, przeszły wszystkie sprawdzenia i padły przy zamykaniu aplikacji na watchdogu Chromium opisanym w [teardown.md](teardown.md).
- Rust: `cargo fmt --check` i `clippy --workspace --all-targets --locked -- -D warnings` czyste. `cargo test --workspace --locked` na MacBooku: 270, 570 i 1870 przeszło, 1 nie: `media::tests::a_recording_needs_a_listed_source_and_its_tool`, którego ta gałąź nie zmienia. Na Studio cały `ade-tauri` przeszedł: 1871.
- Trzy nowe testy Rust uruchomiono najpierw na kodzie sprzed poprawek: wszystkie trzy nie przeszły.
- Web: vitest 3050 (2 pominięte), `tsc`, oxlint i oxfmt czyste.
- Wcześniej, na paczkach z `dbe60e24` i `51ed4b92` i bez powtórzenia po poprawkach: `voice-destinations`, `spaces-and-models`, `codex-chatgpt`, `usage`, `agent-defaults`, `navigation-pages`, `migration` i `palette-navigation` bez niepowodzeń.
- `e2e/settings-browser.config.ts`: 22 przeszły, 3 nie, z tych samych przyczyn co na bazie `6fa2a77b` przed zmianami: oczekiwania nie znają strony SnapShots i piątego wyniku wyszukiwania „confirmation”.

## Czego nie dowiedziono

- Dwóch prawdziwych komputerów w sieci ani uruchomienia na Windows i Linuksie.
- Prawdziwej starszej wersji aplikacji po drugiej stronie i polityki zarządzanej w oknie: sprawdzają je tylko testy Rust.
- Zmiany serwerów MCP, zmiennych środowiskowych i trybu agenta innego komputera przez kliknięcia w oknie: te zapisy sprawdzają testy Rust.
- Pełnego zestawu e2e nie uruchomiono.
- Rozpoznanie sekretu po nazwie lub kształcie nie wykryje każdego, na przykład w skrypcie widocznym przy pełnym dostępie albo w ścieżce adresu serwera MCP dodawanego z tego okna.
