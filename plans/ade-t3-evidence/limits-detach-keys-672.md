# Limity kont, odłączanie sesji i edycja skrótów

Wiersze: USE-03, USE-06, CMD-53, WIN-109, CFG-10, CFG-11

Data: 2026-12-21

Rewizja: ADE 0.1.138, Agent CLI 0.1.142, macOS arm64. Kopia nav51 na Studio z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `ADE-macos-arm64.zip` to `966d0ad81ae46234ced3ad15a1349c3e179527d689d319cdeb571b5a32210ed0`, programu ADE `9b5dd3a73162a60c2bd2c2af19f509d9ec10e853f06f9921a9ad1947e1b709cf`, programu CLI `3d9e7c4c11c4c7893a291eb26de9f633a401dbdbda11298587b0a8f68e2a7290`. Sprawdzono integralność archiwum i podpis lokalny Agent.app.

Test: Playwright na spakowanej aplikacji z osobnym HOME na próbę. Testy sesji uruchamiały procesy Agent CLI z lokalnym serwerem odpowiedzi. Polecenia uruchomiono w `/tmp/ade-663-ui/ade/web` na Mac Studio. Logi są w `/tmp/ade-663-ui`. Wzorzec T3 Code to `3f4e5a218213c8885d9fe10f2c4478829385e5fc`.

Wynik: W `use6-pool-final.log` przeszły 3 próby, w `detach-final.log` 6, w `cfg10-final.log` 10. Szczegóły poniżej.

## Zużycie

- USE-03. W [testach Zużycia](../../ade/web/e2e/usage.e2e.ts) przełącznik „Show usage consumed” w ustawieniach urządzenia przetrwał restart. Zmierzono szerokość paska i jego opis dostępności przed przywróceniem ustawień (42% zużyte) i po nim (58% pozostało). W przedziale 100 dni z czterech wpisów domyślnie widoczne były trzy, dla 1 dnia jeden, dla `unlimited` cztery, a dla błędnego zera trzy. Plik pozostał identyczny. Test Rust obejmuje też granicę 92 dni i okres całkowicie poza zakresem.
- T3 wyklucza generowanie tekstu w Codex i Claude Code 2.0.63+ przez uruchamianie bez zapisu sesji. ADE korzysta z [name_session](../../cli/src/agent/session.rs) i `send_quiet` niezależnie od modelu. [Próba /rename-title-ai](../../ade/web/e2e/serve-commands.e2e.ts) z odpowiedzią zawierającą liczniki tokenów potwierdziła jedno żądanie w statystykach przed regeneracją oraz po udanej próbie, pustej odpowiedzi i błędzie. Próba korzystała z lokalnego modelu, bez kontaktu z usługami dostawców.
- USE-06. W dziennikach dwóch środowisk przygotowano dwa raporty jednego konta (99% i 20%), inne konto (60%) oraz konto bez limitów. Najnowszy raport pierwszego konta i raport drugiego dały 60% pozostałego limitu. Widoczne były dwa indywidualne paski, bez pustego paska dla konta API. IPC zwróciło dwa zamaskowane oznaczenia. Kluczem jest dostawca i pełna nazwa konta. Dla domyślnego logowania bez nazwy dodatkowo rozróżniane są hosty. Brak danych o pojemności planu oznacza równą wagę zgodnie z `packages/shared/src/usageLimits.ts` T3. Nazwy kont były testowe. Sprawdzono dzienniki, bez łączenia się z rzeczywistymi zdalnymi hostami.

Po zastąpieniu wyszukiwania ciągu `older` w całej odpowiedzi IPC (pasował także do `folder`) porównaniem pól sesji i konta w `use6-regression.log` przeszło 30/30 prób strony Zużycie. W `use6-rust.log` przeszło 58 testów modułu, w tym przypadek różnych kont o identycznych ostatnich czterech znakach. W `use6-core.log` sprawdzono, że parser Codex pomija brak odsetka, zachowując jawne zero. Przeszły kontrole zgodności typów IPC, formatowania, Clippy, TypeScript i lint. W `use6-unit-final.log` przeszło 2626 testów interfejsu, 2 pominięto.

## Odłączenie i powrót

- CMD-53. [Próby /detach](../../ade/web/e2e/detach.e2e.ts) sprawdziły pełny tekst zakończenia klienta wraz z `agent attach <id>`. W oknie pozostał szkic. Wysłanie go po odłączeniu terminala dało odpowiedź w tej samej sesji.
- WIN-109. Odłączono okno w trakcie tury. Po wznowieniu dwie odpowiedzi pojawiły się po jednym razie. W drugiej próbie po odłączeniu źródła jego terminal przyjął kolejną wiadomość, a kopia zachowała szkic i przyjęła go po powrocie. [Próby /back](../../ade/web/e2e/serve-tasks.e2e.ts) sprawdziły powrót do właściwego rodzica i komunikaty dla braku rodzica oraz zakończonego procesu.

## Skróty

- CFG-10. W [ustawieniach](../../ade/web/e2e/keys-settings.e2e.ts) i [arkuszu Cmd+/](../../ade/web/e2e/keys.e2e.ts) Escape i Backspace przerwały nagrywanie bez zapisu i zamknięcia widoku. Sprawdzono konflikt, wyszukiwanie, przypisanie, działanie po zapisie, odpięcie i reset.
- CFG-11. [Edycja pliku](../../ade/web/e2e/keys-rules.e2e.ts) zmieniła skrót bez restartu. Sprawdzono warunek fokusu, ostrzeżenie i działanie domyślnych skrótów przy błędnym JSON oraz odmowę nadpisania nowszej wersji. [Próba migracji](../../ade/web/e2e/migration.e2e.ts) potwierdziła zachowanie obcych pól po zapisie, resecie i restarcie przez `keybindings` i `set_keybinding`. W `cfg10-rules.log` przeszły 33 [testy reguł](../../ade/web/src/keys-rules.test.ts), w tym 15 kluczy kontekstu, operatory logiczne i nawiasy, pierwszeństwo ostatniej pasującej reguły, odpięcie przez `null` i granica 256 reguł.
