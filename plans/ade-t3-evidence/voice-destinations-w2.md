# Miejsce transkrypcji dyktowania

## VOX-01

Wiersz: VOX-01

Data: 2026-12-24

Rewizja: gałąź `ade-w2-voice` z bazy `d5e2b573`, commity `1a228d7e`, `4c7deb91`, `e8c099f8` i `040fcf78` (ostatni zmienia tylko test). Aplikacja 0.1.138. Przebiegi w CI: 0e5d347d i 1bd2e805.

- macOS arm64 (Mac Studio), podpisana paczka debug, program `ade-tauri` SHA-256 `ebdbd6d8755df52a3e84d99529bd86ec6e8fdbaf4be8985a6463cde61f143eaf`.
- Linux arm64 (Docker, bez sieci w fazie testu), paczka release `ADE-linux-aarch64.tar.gz` SHA-256 `dd614ff9b1045b7fdc4c547bbe865dc9edd9209ea0e211f6d9ad94442e971c1c`. Drzewo źródeł było takie samo poza późniejszą poprawką testu `040fcf78`.

Wynik: częściowy. Wybór każdego miejsca, klucze, logowanie OpenRouter, modele z ZDR i przypadek brzegowy działają w spakowanej aplikacji na macOS, Linuksie i Windows wobec lokalnych serwerów zastępczych. Nie wykonano żadnego wywołania prawdziwego dostawcy ani rozpoznania mowy przez Apple Speech.

Test: [`voice-destinations.e2e.ts`](../../ade/web/e2e/voice-destinations.e2e.ts), [`voice.e2e.ts`](../../ade/web/e2e/voice.e2e.ts), [`dictation.e2e.ts`](../../ade/web/e2e/dictation.e2e.ts), testy Rust `keychain::tests`, `speech::` (w tym `speech::away` i `speech::keys`) i `linked_hosts`.

### Kroki i to, co pokazały

1. Chmura OpenAI, Grok (xAI) i ElevenLabs. Bez klucza dyktowanie kończy się przed nagraniem błędem „Add your OpenAI API key in Settings → Voice.”. Po zapisaniu klucza każde dyktowanie wysyła jedno żądanie, tylko do wybranego dostawcy, z jego kluczem, modelem i całym nagraniem. Odrzucony klucz (401) daje „ElevenLabs rejected this API key.”, bez treści odpowiedzi serwera, z pustym szkicem i bez startu lokalnego modelu. Wybór i klucz działają po restarcie. Usunięcie klucza usuwa go z pęku kluczy.
2. Klucze. `settings.json` trzyma tylko odwołania `keychain:agent-voice-…`. Przeszukanie HOME testu poza samym pękiem kluczy nie znalazło żadnego klucza, a kontrolnie znalazło odwołanie.
3. OpenRouter. „Sign in with OpenRouter” otwiera `https://openrouter.ai/auth` z PKCE S256. Powrót z cudzym `state` dostaje 404 i nic nie zmienia. Właściwy wymienia kod na klucz z pasującym weryfikatorem. Druga droga, „Use a code instead”, przyjmuje wklejony kod; odrzucony kod zostawia poprzedni klucz. Lista modeli jest pobierana z `zdr=true`, a żądanie transkrypcji ma `provider.zdr: true`. Model usunięty z listy nie jest pytany, a nagranie nie jest wysyłane.
4. Wybrane środowisko. Trzy uruchomione aplikacje, dwie połączone jako „Studio” i „Attic”. Wybrane Studio zwraca swój tekst. Po zamknięciu Studio błąd „Studio did not answer” pojawia się przy pierwszej próbie i po „Try again”. Szkic zostaje pusty, lokalny model (gotowy do użycia) nie startuje, żaden dostawca nie dostaje żądania, a nagranie znika z dysku. Attic działa dopiero po wybraniu go przez użytkownika. Usunięte połączenie jest pokazane jako „Environment no longer linked” i też kończy się błędem.
5. Prawdziwy Whisper w połączonym środowisku (tylko macOS). Dwie aplikacje, whisper.cpp 1.9.6, `ggml-tiny-q5_1` (SHA-256 `818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7`), nagranie z `say` (SHA-256 `249ebf5bcc2f67bbf53db204cc362849699dcd368e5f48511dcc2224018d298a`). Tekst „This is a test of the local speech recognition system” trafił do szkicu, a na komputerze nagrywającym nic nie transkrybowano.
6. Off i Apple Speech. `voice.e2e.ts` (VOX-04) wybiera Off i pokazuje wyłączone dyktowanie, a `dictation.e2e.ts` potwierdza, że na macOS silnik `apple` jest na liście. Rozpoznania mowy przez Apple nie uruchomiono.
7. Pęk kluczy. Test `the_system_store_keeps_replaces_and_forgets_a_key` przeszedł na tymczasowym pęku kluczy macOS; lista pęków właściciela pozostała bez zmian. W kontenerze Ubuntu 24.04 z gnome-keyring 46.1 i libsecret-tools 0.21.4 te same wywołania `secret-tool`, wykonane ze skryptu, zapisały, odczytały, zastąpiły i usunęły wartość.

### Po niezależnym przeglądzie

Poprawka to commit `2ffad924`, sprawdzona na nowych paczkach:

- macOS arm64, podpisana paczka debug: `ade-tauri` SHA-256 `1e32ce3b7ad0ea2c816d9cdef6b64b8d8ec4abfab716149465884d96f3fa8b3d`, `ade-voice` SHA-256 `df25c57f9dcd71ac7a307dc6ab2f69b43db7524835d6065f69eb54a12fb3218b`.
- Linux arm64, paczka release `ADE-linux-aarch64.tar.gz` SHA-256 `e9a62da28102656920af4961c0db72dea73d63a13532f2f577e607acc1d3fda9`, program `ade-tauri` SHA-256 `306ab1056dcf28656cad886c1ff733496f9196387a2b6fbb20b21ae82cc29e76`.

1. Klucz zastąpiony w trakcie mówienia (macOS i Linux, w aplikacji). Nowy klucz trafia pod to samo odwołanie, więc aplikacja wcześniej tego nie zauważała i wysyłała nagranie starym. Teraz dyktowanie kończy się błędem „The ElevenLabs key changed before your recording was sent. Try again.”, serwer nie dostaje żądania, a następne nagranie idzie z nowym kluczem.
2. Długa transkrypcja w połączonym środowisku. Limit wynosi 25 minut zamiast 200 s. Co 20 s aplikacja pyta, czy komputer nadal odpowiada, i po dwóch pytaniach bez odpowiedzi kończy błędem z jego nazwą. Sprawdza to test Rust ze skróconym odstępem, nie prawdziwe długie nagranie.
3. Anulowanie nie dociera do połączonego komputera: zaczęta tam transkrypcja biegnie do końca, a ponowna próba czeka na nią. Tego nie zmieniono.

### Wyniki uruchomień

- Po poprawkach z przeglądu: macOS `voice-destinations` 3/3 z nowym krokiem oraz `voice` 20/20, `dictation`, `voice-settings` i `linked-hosts` razem 12/12. Linux arm64: `voice-destinations` 3/3 z nowym krokiem; reszta tego uruchomienia i jedno niepowodzenie są w [VOX-10](read-aloud-engines-w2.md#vox-10). ade-tauri 1685, vitest 2956.

- macOS: `voice-destinations` i `voice` z `--repeat-each 2`: 52/52. `voice-destinations` po poprawce `040fcf78`: 3/3 (test z prawdziwym Whisperem nie był wtedy włączony). `dictation`, `voice-settings`, `voice-command`, `linked-hosts` i testy ustawień: 43/43.
- Linux arm64: `voice-destinations` i `dictation`: 10/10.
- Rust: ade-core 550, ade-tauri 1642, `cargo fmt --check` i `clippy -D warnings` czyste. Web: vitest 2926 (2 pominięte), `tsc`, oxlint i oxfmt czyste.
- Wcześniejsze uruchomienie, na programie sprzed zmian po clippy, miało 5 niepowodzeń na 38. Trzy to „Teardown watchdog expired” przy zamykaniu, gdy zapytanie o uprawnienie kamery czekało na `tccd` ([teardown.md](teardown.md)). Dwa to gniazdo whisper-server dłuższe niż 104 bajty w długim TMPDIR; po skróceniu TMPDIR przeszły. Zrzuty ekranu ustawień obejrzano, ale doraźny test, który je zrobił, też skończył się komunikatem watchdog.

### Przebiegi w CI, 2026-12-24

Trzy testy `voice-destinations.e2e.ts`: „a cloud provider is used only with a key, which stays in the system keychain”, „OpenRouter signs in with the browser or a code, and only a model without retention hears the user” i „the environment chosen transcribes; when it is gone the error names it and no other place hears the user”.

- macOS 26 arm64 i Ubuntu 24.04 x86-64, przebieg 51427270660 (rewizja 0e5d347d): 3/3 na każdym.
- Windows Server 2025, przebieg 51465713445 (kod 1bd2e805): 3/3. Klucz trafia tam do prawdziwego Menedżera poświadczeń konta runnera. W przebiegu 51427270660 dwa pierwsze testy na Windows nie przeszły; poprawka jest w 1bd2e805.
- „VOX-04: Whisper runtime controls persist, unload and switch off dictation” (wybór Off) i cały `dictation.e2e.ts`: przeszły na trzech systemach w tych samych przebiegach.

Test z prawdziwym Whisperem w połączonym środowisku nie jest włączony w CI. Jego jedyny dowód to punkt 5, macOS.

### Co było symulowane

- Serwery OpenAI, xAI, ElevenLabs i OpenRouter: lokalny serwer na 127.0.0.1 (`ADE_VOICE_CLOUD`), zgodny z ich dokumentacją.
- Przeglądarka przy logowaniu: adres trafiał do pliku (`ADE_FAKE_BROWSER`), a powrót wykonywał test.
- Mikrofon: zastępczy `ffmpeg` z gotowym nagraniem.
- Pęk kluczy w e2e na Linuksie: zastępczy `secret-tool`; prawdziwy sprawdzono osobno, w punkcie 7. Na macOS e2e używa prawdziwego `security` i tymczasowego pęku w HOME testu.
- Tekst z połączonych środowisk w punkcie 4: `ADE_FAKE_DICTATION`. W punkcie 5 działał prawdziwy model.

### Czego nie sprawdzono

- Transkrypcji przez prawdziwe OpenAI, xAI (Grok), OpenRouter i ElevenLabs oraz prawdziwego logowania OpenRouter. Potrzebują płatnych kluczy i konta właściciela.
- Rozpoznania mowy przez Apple Speech. Wymaga zgód systemu na mikrofon i rozpoznawanie mowy, które daje właściciel.
