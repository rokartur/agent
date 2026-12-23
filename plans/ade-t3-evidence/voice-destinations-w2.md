# Miejsce transkrypcji dyktowania

## VOX-01

Wiersz: VOX-01

Data: 2026-12-23

Rewizja: gałąź `ade-w2-voice` z bazy `d5e2b573`, commity `1a228d7e`, `4c7deb91`, `e8c099f8` i `040fcf78` (ostatni zmienia tylko test). Aplikacja 0.1.138.

- macOS arm64 (Mac Studio), podpisana paczka debug, program `ade-tauri` SHA-256 `ebdbd6d8755df52a3e84d99529bd86ec6e8fdbaf4be8985a6463cde61f143eaf`.
- Linux arm64 (Docker, bez sieci w fazie testu), paczka release `ADE-linux-aarch64.tar.gz` SHA-256 `dd614ff9b1045b7fdc4c547bbe865dc9edd9209ea0e211f6d9ad94442e971c1c`. Drzewo źródeł było takie samo poza późniejszą poprawką testu `040fcf78`.

Wynik: częściowy. Wybór każdego miejsca, klucze, logowanie OpenRouter, modele z ZDR i przypadek brzegowy działają w spakowanej aplikacji na macOS i Linuksie wobec lokalnych serwerów zastępczych. Nie wykonano żadnego wywołania prawdziwego dostawcy, rozpoznania mowy przez Apple Speech ani uruchomienia na Windows.

Test: [`voice-destinations.e2e.ts`](../../ade/web/e2e/voice-destinations.e2e.ts), [`voice.e2e.ts`](../../ade/web/e2e/voice.e2e.ts), [`dictation.e2e.ts`](../../ade/web/e2e/dictation.e2e.ts), testy Rust `keychain::tests`, `speech::` i `linked_hosts`.

### Kroki i to, co pokazały

1. Chmura OpenAI, Grok (xAI) i ElevenLabs. Bez klucza dyktowanie kończy się przed nagraniem błędem „Add your OpenAI API key in Settings → Voice.”. Po zapisaniu klucza każde dyktowanie wysyła jedno żądanie, tylko do wybranego dostawcy, z jego kluczem, modelem i całym nagraniem. Odrzucony klucz (401) daje „ElevenLabs rejected this API key.”, bez treści odpowiedzi serwera, z pustym szkicem i bez startu lokalnego modelu. Wybór i klucz działają po restarcie. Usunięcie klucza usuwa go z pęku kluczy.
2. Klucze. `settings.json` trzyma tylko odwołania `keychain:agent-voice-…`. Przeszukanie HOME testu poza samym pękiem kluczy nie znalazło żadnego klucza, a kontrolnie znalazło odwołanie.
3. OpenRouter. „Sign in with OpenRouter” otwiera `https://openrouter.ai/auth` z PKCE S256. Powrót z cudzym `state` dostaje 404 i nic nie zmienia. Właściwy wymienia kod na klucz z pasującym weryfikatorem. Druga droga, „Use a code instead”, przyjmuje wklejony kod; odrzucony kod zostawia poprzedni klucz. Lista modeli jest pobierana z `zdr=true`, a żądanie transkrypcji ma `provider.zdr: true`. Model usunięty z listy nie jest pytany, a nagranie nie jest wysyłane.
4. Wybrane środowisko. Trzy uruchomione aplikacje, dwie połączone jako „Studio” i „Attic”. Wybrane Studio zwraca swój tekst. Po zamknięciu Studio błąd „Studio did not answer” pojawia się przy pierwszej próbie i po „Try again”. Szkic zostaje pusty, lokalny model (gotowy do użycia) nie startuje, żaden dostawca nie dostaje żądania, a nagranie znika z dysku. Attic działa dopiero po wybraniu go przez użytkownika. Usunięte połączenie jest pokazane jako „Environment no longer linked” i też kończy się błędem.
5. Prawdziwy Whisper w połączonym środowisku (tylko macOS). Dwie aplikacje, whisper.cpp 1.9.6, `ggml-tiny-q5_1` (SHA-256 `818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7`), nagranie z `say` (SHA-256 `249ebf5bcc2f67bbf53db204cc362849699dcd368e5f48511dcc2224018d298a`). Tekst „This is a test of the local speech recognition system” trafił do szkicu, a na komputerze nagrywającym nic nie transkrybowano.
6. Off i Apple Speech. `voice.e2e.ts` (VOX-04) wybiera Off i pokazuje wyłączone dyktowanie, a `dictation.e2e.ts` potwierdza, że na macOS silnik `apple` jest na liście. Rozpoznania mowy przez Apple nie uruchomiono.
7. Pęk kluczy. Test `the_system_store_keeps_replaces_and_forgets_a_key` przeszedł na tymczasowym pęku kluczy macOS; lista pęków właściciela pozostała bez zmian. W kontenerze Ubuntu 24.04 z gnome-keyring 46.1 i libsecret-tools 0.21.4 te same wywołania `secret-tool`, wykonane ze skryptu, zapisały, odczytały, zastąpiły i usunęły wartość.

### Wyniki uruchomień

- macOS: `voice-destinations` i `voice` z `--repeat-each 2`: 52/52. `voice-destinations` po poprawce `040fcf78`: 3/3 (test z prawdziwym Whisperem nie był wtedy włączony). `dictation`, `voice-settings`, `voice-command`, `linked-hosts` i testy ustawień: 43/43.
- Linux arm64: `voice-destinations` i `dictation`: 10/10.
- Rust: ade-core 550, ade-tauri 1642, `cargo fmt --check` i `clippy -D warnings` czyste. Web: vitest 2926 (2 pominięte), `tsc`, oxlint i oxfmt czyste.
- Wcześniejsze uruchomienie, na programie sprzed zmian po clippy, miało 5 niepowodzeń na 38. Trzy to „Teardown watchdog expired” przy zamykaniu, gdy zapytanie o uprawnienie kamery czekało na `tccd` ([teardown.md](teardown.md)). Dwa to gniazdo whisper-server dłuższe niż 104 bajty w długim TMPDIR; po skróceniu TMPDIR przeszły. Zrzuty ekranu ustawień obejrzano, ale doraźny test, który je zrobił, też skończył się komunikatem watchdog.

### Co było symulowane

- Serwery OpenAI, xAI, ElevenLabs i OpenRouter: lokalny serwer na 127.0.0.1 (`ADE_VOICE_CLOUD`), zgodny z ich dokumentacją.
- Przeglądarka przy logowaniu: adres trafiał do pliku (`ADE_FAKE_BROWSER`), a powrót wykonywał test.
- Mikrofon: zastępczy `ffmpeg` z gotowym nagraniem.
- Pęk kluczy w e2e na Linuksie: zastępczy `secret-tool`; prawdziwy sprawdzono osobno, w punkcie 7. Na macOS e2e używa prawdziwego `security` i tymczasowego pęku w HOME testu.
- Tekst z połączonych środowisk w punkcie 4: `ADE_FAKE_DICTATION`. W punkcie 5 działał prawdziwy model.

### Czego nie sprawdzono

- Prawdziwych wywołań OpenAI, xAI, OpenRouter i ElevenLabs oraz prawdziwego logowania OpenRouter. Potrzebują kluczy i konta właściciela.
- Apple Speech z prawdziwym mikrofonem i zgodą systemu.
- Windows: testy są przygotowane dla `windows-latest`, ale nie zostały uruchomione. Potwierdzono tylko, że `keychain.rs` i `speech/inputs.rs` przechodzą `clippy -D warnings` dla `x86_64-pc-windows-msvc` w małym osobnym crate; pełnych crate'ów nie dało się tak zbudować, bo zatrzymuje je skrypt `libghostty-vt-sys`.
