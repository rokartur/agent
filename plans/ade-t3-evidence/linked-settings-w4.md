# Ustawienia połączonych komputerów z jednego okna

Data: 2026-12-23

Rewizja: gałąź `ade-w4-settings` z bazy `6fa2a77b`, commity `cf16ff83` (ADR 0010 i dokumentacja), `51ed4b92` (kod) i `dbe60e24` (ponowny odczyt komputera, który wrócił). Aplikacja 0.1.138.

macOS arm64 (MacBook), podpisana paczka debug z drzewa równego `dbe60e24`, program `ade-tauri` SHA-256 `1ed2fbb49a8af5ef226397d3661942aa33c825fe6cd722d12d8d0a82e518bed4`. Każdy „komputer” w teście to osobny HOME na tej samej maszynie, połączony kodem przez `127.0.0.1`, jak w `linked-hosts.e2e.ts`.

Test: [`settings-scope.e2e.ts`](../../ade/web/e2e/settings-scope.e2e.ts), [`settings-hosts.test.ts`](../../ade/web/src/settings-hosts.test.ts), [`settings-start.test.ts`](../../ade/web/src/settings-start.test.ts), testy Rust `linked_hosts::settings::tests` i `linked_hosts::tests`.

## CFG-04

Wiersz: CFG-04

Wynik: zakres „Applying settings for” działa w spakowanej aplikacji na macOS dla wszystkich komputerów, jednego komputera, projektu i checkoutu, razem z przypadkiem brzegowym wiersza.

### Kroki i to, co pokazały

1. Bez połączonych komputerów strona ma dwie zakładki jak dotąd. Po połączeniu zastępuje je jedno menu: „All computers”, komputery, projekty i checkouty.
2. Trzy komputery z różnym `keep_awake`: wiersz pokazuje „Mixed” oraz „This device: On”, „Studio: Off”, „Attic: On”, a kontrolka nie ma wybranej wartości. Wybranie „Off” zapisuje `false` w trzech plikach `settings.json` i pokazuje „Saved on This device, Studio, Attic.”.
3. Projekt „orchard, 2 checkouts” (ten sam zdalny adres repozytorium na dwóch komputerach): zmiana zapisuje się po obu stronach tylko dla projektu. Oba pliki `settings.json` są bajt w bajt takie jak przed zmianą. Wiersz pokazuje „Off, set for this project”.
4. Checkout „orchard on Studio”: wiersz ma „Overrides settings.json”, a „Reset to inherited value” przywraca wartość komputera. Zakres projektu pokazuje potem „Mixed”.
5. Prawo do zmiany ustawień. Pole „May change this computer's settings” jest w oknie zaproszenia domyślnie wyłączone. „Stop … from changing settings” odbiera prawo i następna zmiana jest odrzucona. Test Rust sprawdza, że połączenie bez tego prawa, także zapisane przez starszą wersję, nie czyta i nie zmienia ustawień.
6. Poziom Auto. Zmienne środowiskowe Studio są zablokowane w oknie z powodem. Te same żądania wysłane z pominięciem okna odrzuca zmieniany komputer: włączenie dostępu agentów do przeglądarki, tryb `full-access`, program agenta i skrypt `setup`. Jego `settings.json` się nie zmienił. Test Rust sprawdza każdy poziom, serwery MCP i klucze spoza listy.
7. Sekrety. Strona pokazuje `TEST_TOKEN=[secret]`, a wartości nie ma w treści strony. Tekst wyglądający na sekret jest odrzucany przed wysłaniem i drugi raz przez odbiorcę (testy Rust).
8. Polityka zarządzana i walidacja. Zablokowany klucz odrzuca zmianę z nazwą organizacji, a zła wartość daje ten sam błąd co zmiana lokalna (testy Rust).
9. Starsza wersja. Komputer bez tych ścieżek odpowiada 404. Okno mówi, że nie można go stąd zmienić, a połączenie dalej działa (test Rust na zastępczym transporcie).

## CFG-06

Wiersz: CFG-06

Wynik: ustawienia okna i komputera są rozdzielone, przeniesienie działa raz, a komputer offline zachowuje wartości. Sprawdzone w spakowanej aplikacji na macOS.

### Kroki i to, co pokazały

1. Podział: klucz należy do okna, gdy czyta go tylko okno, a w innym przypadku do komputera. W złym miejscu były `language` i `thread_details`. Są teraz w `localStorage` (`agent.settings.device.v1`) i nie ma ich na liście kluczy dla innych komputerów.
2. Przeniesienie: `settings.json` z `language: polish`, `thread_details: false` i `keep_awake: false` ma po starcie tylko `keep_awake`, a okno jest po polsku. Po ręcznym dopisaniu `language: english` i restarcie okno zostaje po polsku, a klucz znika z pliku. Gdy pamięć okna odrzuca zapis, klucz zostaje w `settings.json` (test jednostkowy).
3. Komputer offline: po zamknięciu Attic zmiana dla wszystkich komputerów daje „Saved on This device, Studio.” i „Not changed on Attic: …”. Attic jest na liście „Computers left out”. Jego plik zachował wartość, także po ponownym starcie. „Try again” tylko odczytuje go ponownie i wiersz pokazuje „Mixed”.

## Wyniki uruchomień

- `settings-scope.e2e.ts`: 3/3, potem `--repeat-each 3`: 9/9. Wcześniejsze próby zatrzymały się na złej nazwie poziomu w teście, na sprawdzaniu dostępności obejmującym listę stron (kontrast i kolejność nagłówków, lista sprzed tej zmiany) i na tym, że strona nie odczytywała ponownie komputera, który wrócił. To ostatnie było błędem aplikacji i poprawia je `dbe60e24`.
- Na tej samej paczce: `settings`, `linked-hosts`, `thread-details`, `voice-destinations`, `spaces-and-models`, `codex-chatgpt`, `usage`: 60/60. Na paczce z `51ed4b92`: `settings`, `thread-details`, `linked-hosts`, `agent-defaults`, `navigation-pages`, `migration`, `palette-navigation`: 53/53.
- `settings-browser.config.ts`: 22 przeszły, 3 nie. Te same 3 nie przechodzą na bazie `6fa2a77b`: oczekiwania nie znają strony SnapShots i piątego wyniku wyszukiwania „confirmation”.
- Rust na `51ed4b92` (później bez zmian w Rust): `cargo fmt --check` i `clippy --workspace --all-targets --locked -- -D warnings` czyste, testy 270, 570 i 1868, bez niepowodzeń.
- Web: vitest 3046 (2 pominięte), `tsc`, oxlint i oxfmt czyste.

## Czego nie dowiedziono

- Dwóch prawdziwych komputerów w sieci ani uruchomienia na Windows i Linuksie.
- Prawdziwej starszej wersji aplikacji po drugiej stronie i polityki zarządzanej w oknie: sprawdzają je tylko testy Rust.
- Zmiany serwerów MCP, zmiennych środowiskowych i trybu agenta innego komputera przez kliknięcia w oknie: te zapisy sprawdzają testy Rust.
- Pełnego zestawu e2e nie uruchomiono.
- Rozpoznanie sekretu po nazwie lub kształcie nie wykryje każdego.
