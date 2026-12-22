# Głos, audio, załączniki multimedialne, adnotacje, zrzuty i nagrania — kontrakt, kryteria, dowody

Obszar: dyktowanie i nagranie audio w kompozytorze, strona ustawień Voice z modelami whisper, czytanie odpowiedzi na
głos, odtwarzanie audio/wideo załączników, podgląd i menu załączników, adnotacje obrazów, zrzut i nagranie wybranego
okna albo urządzenia (symulator iOS, Android). **Nie obejmuje**: T3 Connect, chmurowych dostawców STT/TTS, nagrywania
kart przeglądarki w aplikacji (T3-134), narzędzi `device_*` po stronie agenta (T3-137/138), rejestru skrótów.

Wzorzec: T3 Code `0.1.18-nightly.20261220.6517` (`3f4e5a21`) — `docs/user/{voice-input,composer,snap-shot,devices}.md`,
`apps/web/src/components/chat/{ComposerSpeechButton,VoiceInputPill,VoiceLevelLine,VoiceInputErrorPill,ImageAnnotationOverlay,ReadAloudBar,ReadAloudButton}.tsx`,
`apps/web/src/lib/annotationStroke.ts`, `packages/client-runtime/src/voice-input/controller.ts`. Rejestr:
[t3-actions.md](t3-actions.md) T3-010, T3-059, T3-075…T3-080, T3-119/120, T3-137/138. CLI: `cli/src/tui/voice.rs`,
`cli/src/tui/voice_models.rs` (CMD-20, KEY-17, SET-14, SET-15). Wcześniejsze ADE: `git show HEAD:ade/tauri/src/speech.rs`,
`HEAD:ade/web/src/{dictation.tsx,annotate-dialog.tsx,composer-attachments.ts,use-read-aloud.ts,window-snapshot.tsx}`.

Zakres plików tej części: `ade/tauri/src/{speech,media}.rs` z podmodułami, `ade/web/src/{annotate*,dictation*,
read-aloud*,use-read-aloud*,media*,composer-attachments*,audio*,voice*,window-snapshot*}.ts*`, `ade/web/e2e/{dictation*,
voice*,media*,window-snapshot*,annotate*}.ts` (bez `voice-command.e2e.ts`, który napisał główny wątek), ten dokument.
Rejestrację komend, uprawnienia, manifest i montaż komponentów wykonał główny wątek według sekcji „Kontrakt”.

## Zasady (obowiązują każdy wiersz)

1. **Mikrofon i ekran tylko na wyraźną czynność użytkownika.** Żadna komenda nie startuje przechwytywania przy
   montowaniu komponentu ani przy sprawdzaniu dostępności. `voice_status`, `dictation_available`, `media_sources` i
   `media_permissions` tylko pytają o stan, bez okna zgody systemu.
2. **Głos i obraz nie wychodzą z urządzenia.** Rozpoznawanie: Apple Speech na urządzeniu albo lokalny `whisper-server`
   na gnieździe uniksowym w prywatnym katalogu (0700). Czytanie: głosy systemu (`speechSynthesis`). Jedyne połączenie
   sieciowe tej części to pobranie modelu whisper, wyłącznie po kliknięciu „Download”, wyłącznie `curl`-em po HTTPS z
   adresu z listy CLI, ze sprawdzeniem rozmiaru i SHA-256. Dostawców chmurowych nie ma — to jawny brak.
3. **Strona nie wskazuje dowolnych plików.** `media_attachment`/`media_open`/`media_save` przyjmują wyłącznie ścieżki
   wewnątrz `store.blobs()` po `canonicalize`. Identyfikator urządzenia przechodzi walidację `[A-Za-z0-9._:-]+` i nie
   zaczyna się od `-`; identyfikator okna to `u32`; nazwa modelu musi być na liście albo w katalogu modeli.
4. **Szkic nietknięty przy każdym błędzie i anulowaniu.** Dyktowanie wstawia tekst przy kursorze dopiero po dobrym
   zakończeniu; `Esc` odrzuca nagranie; błąd zostawia tekst i załączniki bez zmian.
5. **Jedno przechwytywanie naraz na rodzaj.** Nowe `dictation_start` kończy poprzednie bez wyniku; drugie nagranie
   ekranu jest odrzucane („A recording is already running. Stop it first.”). Zamknięcie aplikacji kończy procesy
   potomne (`Drop`).
6. **Pliki tymczasowe** powstają z `create_new` i prawami `0600`, giną po odebraniu albo anulowaniu.
7. **Testy bez mikrofonu, prawdziwych okien, urządzeń i sieci.** Narzędzia (`ffmpeg`, `whisper-server`,
   `screencapture`, `xcrun`, `adb`, `curl`) są wstrzykiwane; testy używają skryptów-atrap i gniazd lokalnych.

## Kontrakt (stan wpięty przez główny wątek)

### Rust

`main.rs`: `mod media; mod speech;`, `.manage(media::Media::new())`, `.manage(speech::Speech::new())`. `commands.rs` i
`capabilities/default.json` zawierają wszystkie 21 komend (`allow-…` w kebab-case). `Cargo.toml` (macOS): `block2`,
`cpal`, `objc2`, `objc2-av-foundation`, `objc2-avf-audio`, `objc2-foundation`, `objc2-speech`. `ade/Info.plist`:
`NSMicrophoneUsageDescription`, `NSSpeechRecognitionUsageDescription`. `ade/Agent.entitlements`:
`com.apple.security.device.audio-input`. CSP: `media-src 'self' blob:` (podgląd wideo), `connect-src` bez zmian —
strona niczego nie pobiera, modele ściąga proces `curl`.

| Komenda | Argumenty (JS) | Wynik | Uwagi |
|---|---|---|---|
| `dictation_available` | – | `bool` | jakikolwiek silnik gotowy; odpowiedź pamiętana 2 s |
| `voice_status` | – | `VoiceStatus` | silniki z powodem niedostępności, model i język z `~/.agents/settings.json`, lista modeli |
| `voice_settings_set` | `language?: string`, `model?: string` | `VoiceStatus` | zapis `voice_language`/`voice_model` do `~/.agents/settings.json`, reszta pliku zostaje; oba pola albo żadne |
| `voice_model_download` | `name` | `VoiceStatus` | tylko model z listy CLI; wymaga `curl`; drugi start tego samego modelu nic nie robi |
| `voice_model_cancel` | `name` | `VoiceStatus` | kończy transfer i usuwa część |
| `voice_model_delete` | `name` | `VoiceStatus` | odmowa dla modelu w użyciu i dla trwającego pobierania; usuwa też część |
| `dictation_start` | `channel: Channel<DictationEvent>`, `options: DictationOptions` | `Result<(), String>` | błąd tekstem `kod: komunikat` |
| `dictation_stop` | – | `()` | `transcribing` → `final`/`audio`/`error` → `stopped` |
| `dictation_cancel` | – | `()` | tylko `stopped` |
| `dictation_audio` | – | surowe bajty WAV | jednorazowo po zdarzeniu `audio` |
| `media_sources` | – | `MediaSources` | okna + uruchomione symulatory + urządzenia Android; brak narzędzia to notatka |
| `media_capture` | `source: CaptureSource` | `MediaFile[]` | okno: PNG + notatka `.md`; urządzenie: PNG |
| `media_record_start` | `source` | `RecordingInfo` | limit 180 s, potem nagranie kończy się samo |
| `media_record_stop` | `id` | `MediaClip` | plik gotowy do odebrania; > 50 MiB trafia do Downloads zamiast do wiadomości |
| `media_record_cancel` | `id` | `()` | kończy nagrywarkę, usuwa plik |
| `media_clip` | `id` | surowe bajty | jednorazowo, usuwa plik tymczasowy; nieodebrane ginie po 60 s |
| `media_attachment` | `path` | surowe bajty | tylko `store.blobs()`, ≤ 64 MiB |
| `media_open` | `path` | `()` | typy z listy bezpiecznych otwiera domyślna aplikacja, resztę pokazuje w folderze |
| `media_save` | `path` | `string` (ścieżka kopii) | kopia w Downloads jako `nazwa`, `nazwa-2`…; nic nie nadpisuje |
| `media_permissions` | – | `MediaPermissions` | `CGPreflightScreenCaptureAccess`, `AXIsProcessTrusted`, bez okna zgody |
| `media_open_privacy` | `pane: PrivacyPane` | `()` | panel Prywatność w Ustawieniach systemu |

Typy (pola i warianty `snake_case`; `media-ipc.ts` trzyma te same kształty po stronie strony):

```rust
pub struct DictationOptions { pub mode: DictationMode, pub engine: Option<String>, pub language: Option<String> }
pub enum DictationMode { Transcribe, Audio }
#[serde(tag = "kind")]
pub enum DictationEvent {
    Started { engine: String }, Level { level: f32 }, Partial { text: String }, Transcribing,
    Final { text: String }, Audio { name: String, seconds: f32 }, Error { code: String, message: String }, Stopped,
}
pub struct VoiceStatus { engines: Vec<VoiceEngine>, engine: Option<String>, recorder: Option<String>, model: String, language: String, models: Vec<VoiceModel> }
pub struct VoiceEngine { id: String, label: String, available: bool, live: bool, reason: Option<String> }
pub struct VoiceModel { name: String, bytes: u32, speed: u8, accuracy: u8, known: bool, state: ModelState, received: u32, problem: Option<String> }
pub enum ModelState { Installed, Downloading, Partial, Missing }
#[serde(tag = "kind")]
pub enum CaptureSource { Window { id: u32 }, Simulator { id: String }, Android { id: String } }
pub struct MediaSources { windows: Vec<WindowSource>, devices: Vec<DeviceSource>, notes: Vec<String> }
pub struct WindowSource { id: u32, app: String, title: String, label: String }
pub struct DeviceSource { id: String, kind: DeviceKind /* simulator | android */, name: String, detail: String }
pub struct MediaFile { name: String, mime: String, data: String /* base64 */ }
pub struct RecordingInfo { id: String, name: String, limit_seconds: u32 }
pub struct MediaClip { id: String, name: String, mime: String, bytes: u32, seconds: f32 }
pub struct MediaPermissions { screen_recording: Permission, accessibility: Permission } // granted | denied | unknown
pub enum PrivacyPane { ScreenRecording, Accessibility, Microphone, SpeechRecognition }
```

Kody błędów dyktowania (`DictationEvent::Error.code`, też prefiks `Err` z `dictation_start`), z etykietami T3:
`microphone-blocked` „Mic blocked”, `microphone-missing` „No mic found”, `microphone-failed` „Mic failed”,
`unavailable` „Voice input unavailable”, `start-failed` „Could not start”, `no-speech` „No speech heard”,
`transcription-failed` „Transcription failed”, `interrupted` „Recording interrupted”.

Silniki (`VoiceEngine.id`): `apple` — macOS, `SFSpeechRecognizer` na urządzeniu + `cpal`, wyniki częściowe na żywo;
`whisper` — jak `/voice` w CLI: `ffmpeg` nagrywa 16 kHz mono WAV, `whisper-server -m ~/.agents/models/ggml-<model>.bin`
na gnieździe uniksowym, `POST /inference`; `fake` — tylko z `ADE_FAKE_DICTATION`. Tryb `audio` oddaje WAV jako
załącznik `voice-RRRRMMDD-GGMMSS.wav`. Limit nagrania: 5 min po stronie strony, 5 min 15 s w Ruście.

Modele: lista i sumy są listą CLI (`cli/src/tui/voice_models.rs`, 32 wiersze; test porównuje tabele wiersz po
wierszu). Plik `~/.agents/models/ggml-<nazwa>.bin`, część `…bin.part`. `curl --fail --location --silent --show-error
--proto =https --proto-redir =https --connect-timeout 30 --speed-limit 1 --speed-time 60 [--continue-at <mam>] --output
<część> <url>`; część zostaje po zerwaniu i jest wznawiana, serwer bez wznawiania (kod 33) traci część; plik ląduje na
miejscu tylko cały i zgodny z rozmiarem i SHA-256, inaczej jest usuwany.

Zmienne dla testów: `ADE_FAKE_DICTATION="słowa"` — jedyny silnik to `fake` („Test voice”), nagrywarka audio daje pół
sekundy tonu; `[silence]` i `[blocked]` wywołują błędy `no-speech` i `microphone-blocked`. `ADE_MEDIA_TOOLS=<katalog>` —
`screencapture`, `xcrun`, `adb` i (pod atrapą głosu) `curl` są brane wyłącznie z tego katalogu, okna z
`windows.json`, „otwarcia” trafiają do `opened.log`, zapisy do `<katalog>/Downloads`, zgody są `granted`.

### Strona

| Miejsce (główny wątek) | Co jest zamontowane | Skąd |
|---|---|---|
| `composer.tsx`, narzędzia kompozytora | `<ComposerAddMenu sessionId={id} />` — menu „+”: „Attach a window snapshot” (Mac), „Capture a device screen”, „Record a window or device”, „Record audio”, „Annotate an image”; most `attachToComposer` | `./window-snapshot` |
| `composer.tsx`, akcje | `<DictationControls ref={dictation} />`; `/voice` woła `dictation.current.start({ enter: "stop" })` | `./dictation` |
| `composer.tsx`, nad polem | `<ReadAloudBar />` | `./read-aloud-bar` |
| `thread-view.tsx`, pasek wiersza odpowiedzi | `<ReadAloudButton id text />` | `./read-aloud-bar` |
| `thread-view.tsx`, załączniki promptu | `<MediaAttachment path />` | `./media-view` |
| `thread-view.tsx`, obraz od agenta | `<MediaImage src />` | `./media-view` |
| `settings-page.tsx`, strona „Voice” (tylko urządzenie) | `VoiceSettingsPanel` ładowany leniwie | `./voice-settings` |
| `workspace.tsx`, `/voice settings` | otwiera Ustawienia na stronie „Voice” | – |
| `browser-tab.tsx`, „Draw on a screenshot” | `<AnnotateDialog file onDone onCancel />` | `./annotate-dialog` |

`DictationHandle` (ref kompozytora): `start({ enter?: "send" | "stop" }): Promise<DictationStart>` — nigdy nie
odrzuca i nie zmienia szkicu; `{ started: true }` albo `{ started: false, reason: "unavailable" | "disabled" | "busy" |
"failed", message, code? }`; `stop()`, `cancel()`, `recording()`. Preferencje urządzenia (`media-prefs.ts`,
`localStorage` `agent.media.prefs.v1`): `voiceEngine` („auto” albo id), `readAloudRate` (0.75/1/1.25/1.5),
`skipCodeBlocks`. Skrót dyktowania: `Mod+Shift+D` (właściwość `shortcut`).

Etykiety dostępności używane przez testy: mikrofon „Start voice input” / „Stop voice input”; `role="status"` „Voice
input”; czytanie „Read aloud” / „Stop reading” / „Pause reading” / „Resume reading” / „Read-aloud speed”; adnotacje:
okno „Draw on {nazwa}”, grupy „Drawing tool”, „Stroke color”, przyciski „Draw”, „Arrow”, „Text”, „Erase”, „Undo”,
„Cancel”, „Done”, pole „Text label”; zrzuty: okna „Attach a window snapshot”, „Capture a device screen”, „Record a
window or device”, „Record audio”; podgląd obrazu: pasek „Image viewer” z „Zoom in”, „Zoom out”, „Fit”; załącznik
„{nazwa} attachment” z menu „Copy image”, „Copy path”, „Open”, „Save to Downloads”; odtwarzacz „Audio {nazwa}” z
suwakiem „Position in {nazwa}”.

## Kryteria i brzegi

Kolumna „Testy”: **J** = vitest (zielony w moim scratchu na Studio, patrz Dowody), **R** = test Rust w podanym pliku
(zielony w przebiegach głównego wątku, patrz Dowody), **E** = spec Playwright zapisany; wyniku jego przebiegu nie
dostałem, więc zachowanie w zbudowanej aplikacji jest nieudowodnione.

### A. Dyktowanie i nagranie audio (T3-075…078, CMD-20, KEY-17)

| ID | Kryterium | Brzeg | Testy |
|---|---|---|---|
| VO-01 | Mikrofon w kompozytorze widać tylko, gdy silnik jest gotowy; start → `preparing` → `recording`; przycisk 28×28 jak w T3, `aria-pressed`. | brak silnika → przycisku nie ma; brak komendy → bez błędu | J `dictation.test.tsx`, E `dictation` (5. test) |
| VO-02 | Stop: `transcribing`, tekst w miejscu kursora ze spacją na granicy słów, bez podwójnych spacji. | pusty szkic; kursor w środku; zaznaczenie zastąpione | J `voice.test.ts`, E `dictation` (1.) |
| VO-03 | `Esc` i przycisk odrzucenia kończą nagranie bez słów; szkic bez zmian. | `Esc` bez nagrania nie jest przechwytywany | J, E `dictation` (2.) |
| VO-04 | Słowa częściowe widać w pigułce stanu, nie w szkicu. | brak częściowych → „Listening…” | J `dictation.test.tsx`, E `dictation` (1.) |
| VO-05 | Miernik: 24 słupki z historii `level`. | wartości spoza 0..1 i NaN przycinane | J `voice.test.ts`, `dictation.test.tsx` |
| VO-06 | Błąd ma etykietę T3; „No speech heard” znika po 2,5 s; zablokowany mikrofon prowadzi do właściwego panelu Ustawień. | błąd startu nie zostawia stanu `recording` | J, E `dictation` (4.) |
| VO-07 | Limit 5 minut: nagranie kończy się samo i jest przepisywane. | – | J `voice.test.ts` (zegar atrapa), R `whisper.rs` |
| VO-08 | Wyślij podczas nagrywania kończy je, wstawia słowa i wysyła. | pusta transkrypcja nic nie wysyła | J, E `dictation` (3.) |
| VO-09 | „Record audio”: WAV 16 kHz mono jako załącznik `voice-<czas>.wav`; „Discard” nic nie dołącza; czeka, aż skończy się dyktowanie. | puste nagranie → „No speech heard” | J `audio.test.ts`, `dictation.test.tsx`; R `speech.rs`; E `voice` (5.) |
| VO-10 | `Mod+Shift+D` przełącza dyktowanie z pola kompozytora. | skrót wyłączany właściwością | E `dictation` (3.) |
| VO-11 | `whisper`: `ffmpeg` nagrywa, `whisper-server` przepisuje po gnieździe, segmenty łączone, cisza → `no-speech`. | brak binarki → `start-failed`; brak modelu → `unavailable` ze ścieżką; serwer pada → `transcription-failed` | R `whisper.rs` (15) |
| VO-12 | Poziom liczony z dopisywanych próbek WAV (RMS×4), nagłówek z `LIST` pomijany. | nieparzysty ostatni bajt pominięty | R `pcm.rs` (5) |
| VO-13 | Anulowanie kończy `ffmpeg` i serwer, usuwa WAV i gniazdo; strona, która znika, anuluje. | anulowanie bez sesji nic nie robi | R `whisper.rs`, `speech.rs` |
| VO-14 | `apple`: odmowa mikrofonu/rozpoznawania → `microphone-blocked` z instrukcją; brak klucza Info.plist → `unavailable`. | pusty wynik → `no-speech` | R `apple.rs` (tylko przepróbkowanie); reszta nieudowodniona bez mikrofonu |
| VO-15 | `fake`: `started`, poziomy, słowa częściowe, `final`; w trybie `audio` WAV odbierany raz. | znaczniki `[silence]`, `[blocked]` | R `speech.rs` (17) |
| VO-16 | `/voice`: `DictationHandle.start` odpowiada typem, nigdy nie odrzuca, odmowa zostawia szkic; Enter kończy i zostawia słowa w szkicu. | brak silnika, wyłączony kompozytor, nagranie w innym wątku, błąd startu | J `voice.test.ts`, `dictation.test.tsx`; E `voice-command` (główny wątek) |

### B. Ustawienia głosu i modele (CMD-20 `/voice settings`, SET-14, SET-15)

| ID | Kryterium | Brzeg | Testy |
|---|---|---|---|
| VS-01 | `/voice settings` otwiera Ustawienia na stronie „Voice” i nic z tego nie trafia do modelu ani do szkicu. | strona tylko dla urządzenia (bez zakładek zakresu) | E `voice-settings` |
| VS-02 | Strona pokazuje silniki ze stanem, język, model w użyciu i listę modeli (rozmiar, szybkość, dokładność, stan), z wyszukiwaniem. | model `.en` z językiem innym niż angielski ma notatkę; model spoza listy jest pokazany jako własny | J `voice-settings.test.tsx` (18), E `voice` (1.) |
| VS-03 | Wybór języka i modelu zapisuje `voice_language`/`voice_model` tam, gdzie czyta je CLI, bez ruszania reszty pliku. | kod języka spoza wzorca, nieznany model i model niepobrany są odrzucane zdaniem; odmowa nie zapisuje niczego | R `speech.rs`; E `voice` (1., 4.), `voice-settings` |
| VS-04 | Lista modeli jest listą CLI: te same nazwy, rozmiary, SHA-256, kolejność i adres. | wiersz dodany tylko w CLI albo tylko tutaj → test czerwony | R `models.rs` `the_list_is_the_clis` |
| VS-05 | Pobranie: tylko `curl`, tylko HTTPS, wznowienie od części, anulowanie usuwa część, plik ląduje tylko cały i zgodny z rozmiarem i SHA-256. | brak `curl`; zerwany transfer; serwer bez wznawiania; złe bajty; drugi start ignorowany | R `models.rs` (14); E `voice` (2.) |
| VS-06 | Usunięcie po drugim naciśnięciu („Delete for good?”); model w użyciu i trwające pobieranie są chronione. | usunięcie samej części | R `models.rs`; E `voice` (1., 4.) |
| VS-07 | Silnik, prędkość czytania i pomijanie kodu są wyborami urządzenia i zostają po ponownym otwarciu. | uszkodzony wpis w `localStorage` → wartości domyślne | J `media-prefs.test.ts`; E `voice` (3.) |

### C. Czytanie na głos (T3-079)

| ID | Kryterium | Brzeg | Testy |
|---|---|---|---|
| RA-01 | „Read aloud” czyta odpowiedź głosem systemu; przycisk staje się „Stop reading”. | brak `speechSynthesis` → przycisku nie ma | J `read-aloud*.test`, E `voice` (6.) |
| RA-02 | Bloki kodu pomijane (domyślnie), składnia Markdown nieczytana. | sam kod → „Nothing to read here.”; pomijanie wyłączone → czyta kod | J, E `voice` (6.) |
| RA-03 | Tekst dzielony na fragmenty ≤ 2048 znaków na granicach zdań. | zdanie dłuższe niż limit; brak białych znaków | J `read-aloud.test.ts` |
| RA-04 | Pasek nad kompozytorem: pauza/wznowienie, stan, prędkość 0.75/1/1.25/1.5, stop. | zmiana prędkości w trakcie startuje od ostatniej granicy słowa | J, E `voice` (6.) |
| RA-05 | Jedno czytanie naraz; start odtwarzania audio pauzuje czytanie. | stop między fragmentami nie wznawia | J `read-aloud.test.ts`, `audio.test.ts` |
| RA-06 | Błąd silnika → stan `error`, bez zawieszonego `reading`. | `interrupted`/`canceled` po Stop nie jest błędem | J |
| RA-07 | Bieżące słowo (zdarzenia `boundary`) pokazane w pasku. | silnik bez `boundary` → postęp po fragmentach | J; „Read from here” — brak, patrz Realne braki |
| RA-08 | `useReadAloud()` zachowuje kształt `{ reading, read?, stop }`. | odmontowanie zatrzymuje czytanie | J |

### D. Załączniki i odtwarzanie (T3-059, T3-119/120)

| ID | Kryterium | Brzeg | Testy |
|---|---|---|---|
| AT-01 | Rodzaj z typu MIME, a gdy pusty/`octet-stream` — z rozszerzenia. | wielkie litery; `.heic` bez podglądu; brak rozszerzenia | J `media.test.ts` |
| AT-02 | Limity T3: ≤ 100 plików, obraz ≤ 10 MiB, obrazy razem ≤ 80 MiB, inne ≤ 50 MiB; odrzucone wymienione z powodem. | dokładnie na granicy przechodzi | J `media.test.ts` |
| AT-03 | Obraz → miniatura; klik otwiera podgląd z powiększeniem 100…800% przyciskami i klawiszami `+` `=` `-` `0`, także zaraz po otwarciu; `Esc` zamyka. | końce zakresu wyłączają przyciski | J `media-view.test.tsx`, E `media` (1.) |
| AT-04 | Audio → odtwarzacz: start/pauza, suwak (Home, End, strzałki), czas, kształt fali; nic nie jest ładowane przed pierwszym Play. | plik nie dekoduje się → komunikat i „Open”; dwa odtwarzacze nie grają naraz | J `audio.test.ts`, `media-view.test.tsx`; E `media` (2.) |
| AT-05 | Wideo → odtwarzacz z `blob:`; gdy nie da się odtworzyć → kafelek z „Open”. | – | J, E `media` (2., ścieżka błędu) |
| AT-06 | Menu załącznika: „Copy image” (tylko obraz), „Copy path”, „Open”, „Save to Downloads”; zwykły klik na kafelku pliku też je otwiera. | plik wykonywalny jest pokazywany w folderze, nie uruchamiany | J; R `media.rs`; E `media` (3.) |
| AT-07 | `attachToComposer(sessionId, files)` dokłada pliki do szkicu tej sesji; wysłane przed montażem czekają. | inna sesja ich nie dostaje | J `composer-attachments.test.ts` |
| AT-08 | `media_attachment`/`media_open`/`media_save` obsługują tylko pliki magazynu. | `..`, dowiązanie na zewnątrz, katalog, brak pliku, ścieżka względna i pusta → odmowa; kopia nie nadpisuje | R `media.rs`; E `media` (4.) |

### E. Adnotacje obrazów (T3-059 `ImageAnnotationOverlay`)

| ID | Kryterium | Brzeg | Testy |
|---|---|---|---|
| AN-01 | Narzędzia Draw (D), Arrow (A), Rectangle (R), Text (T), Erase (E); kolory: akcent, `#ef4444`, `#f59e0b`, `#22c55e`, biały, czarny. | litery wpisywane w etykiecie są tekstem, nie skrótem | J `annotate.test.ts`, `annotate-dialog.test.tsx`; E `annotate` (1.) |
| AN-02 | Kreska wygładzana krzywymi; grubość 4 px CSS w pikselach obrazu; ląduje pod wskaźnikiem. | pojedyncze kliknięcie → kropka; punkty poza obrazem przycinane | J; E `annotate` (1.) |
| AN-03 | Strzałka z grotem `min(4,5×grubość, 0,65×długość)`. | krótsza niż 4 px odrzucana | J; E `annotate` (1.) |
| AN-04 | Tekst: klik stawia etykietę, Enter zatwierdza, `Esc` porzuca samą etykietę. | pusta etykieta nie powstaje; klik obok zatwierdza bieżącą | E `annotate` (1.) |
| AN-05 | Gumka usuwa jeden element pod wskaźnikiem. | nic pod wskaźnikiem → bez zmian | J; E `annotate` (1.) |
| AN-06 | Undo przyciskiem i `Mod+Z`, także po gumce; Done spłaszcza w naturalnym rozmiarze. | Done bez zmian zamyka bez nowego pliku | J; E `annotate` (1., 2.) |
| AN-07 | [CHAT-33](chat559.md#adnotacje-obrazów) wymaga zapisu PNG również dla JPEG/WebP; kopia zastępuje oryginał w szkicu, o ile mieści się w limitach. | Cancel i `Esc` zostawiają szkic; błąd zapisu → komunikat, oryginał zostaje | J; E `annotate` (1., 2.) |
| AN-08 | Klawisze działają wszędzie w oknie: zaraz po otwarciu, po kliknięciu w obraz i po zakończeniu etykiety; Enter to Done, chyba że fokus jest na przycisku. Kilka obrazów → wybór; obraz nie do odczytania → komunikat, narzędzia i klawisze wyłączone. | bez obrazu Enter niczego nie dołącza i nie zamyka | E `annotate` (1., 2.); `browser` SHOT-02 (główny wątek) |

### F. Zrzuty i nagrania okien i urządzeń (T3-080, T3-137/138, T3-010)

| ID | Kryterium | Brzeg | Testy |
|---|---|---|---|
| CP-01 | „Attach a window snapshot”: wybór okna dokłada PNG + notatkę `.md`; szkic zostaje. | okno zamknięte → „The window has closed.”; brak obrazu → sama notatka z wyjaśnieniem | R `media.rs`; J; E `window-snapshot` (4., 5.) |
| CP-02 | `media_sources` łączy okna, uruchomione symulatory i urządzenia Android; samo listowanie niczego nie przechwytuje. | brak narzędzia, zawieszone narzędzie, urządzenie nieautoryzowane → notatka | R `media.rs`, `devices.rs`; E (1.) |
| CP-03 | Zrzut urządzenia: `simctl io <udid> screenshot`, `adb exec-out screencap -p`. | wynik nie jest PNG → błąd; id z `-` → odmowa przed uruchomieniem narzędzia | R; E (2., 6., 7.) |
| CP-04 | Nagranie: `screencapture -v -x -V 185 -l<id>`, `simctl io recordVideo --codec=h264`, `adb shell screenrecord`; Stop wysyła SIGINT i czeka na plik. | drugie nagranie odrzucone; nagrywarka odmawia → powód; brak pliku → błąd | R `record.rs` (8); E (8., 9., 11.) |
| CP-05 | `media_clip` oddaje bajty raz; plik > 50 MiB trafia do Downloads. | nieznane id; nagranie nieodebrane ginie po 60 s; strona, która nie zatrzyma, jest wyręczana po 10 s | R `media.rs` |
| CP-06 | `media_permissions` i `media_open_privacy`: stan zgód bez okna systemowego, właściwy panel. | poza macOS `unknown` | R; E (2.) |
| CP-07 | UI nagrywania: źródło → „Recording…” z czasem → „Stop and attach” / „Discard”; `Esc` odrzuca. | następne nagranie startuje od razu po odrzuceniu | J `window-snapshot-dialogs.test.tsx`; E (10.) |

## Zmiany po integracji: kryterium i brzeg zapisane przed zmianą

| Zmiana | Kryterium | Brzeg | Stan testu |
|---|---|---|---|
| `speech/models.rs`, test `the_list_is_the_clis` (zgłoszone: lewa 33, prawa 32) | porównuje samą tabelę `WHISPER_MODELS` CLI z naszą: zadeklarowana długość, wiersze i kolejność | pomocniczy `WhisperModel { name: "test" … }` z testów CLI nie jest wierszem listy | czerwony w `studio-bind10.log`; po poprawce nieuruchomiony przeze mnie (cargo jest po stronie głównego wątku) |
| `speech/pcm.rs`, `level_of` (clippy) | `as_chunks::<2>()` zamiast `chunks_exact(2)`, wynik bez zmian | nieparzysty ostatni bajt pominięty (istniejący test) | clippy czerwony u głównego wątku; po poprawce nieuruchomiony przeze mnie |
| `annotate-dialog.tsx`, `media-view.tsx`: obsługa klawiszy na oknie dialogowym | klawisze działają tam, gdzie jest fokus okna; okno adnotacji bierze fokus samo (`initialFocus="content"`) | wpisywanie etykiety, Enter na przycisku, brak obrazu | usterka znaleziona czytaniem kodu biblioteki (fokus trafiał na „Close” albo na samo okno, a handler był na wewnętrznym `div`); testy E `annotate` i `media` (1.) zapisane, **bez przebiegu czerwonego i zielonego** |
| `annotate-dialog.tsx`: kształt pod wskaźnikiem czytany z `ref` | kolejne ruchy wskaźnika między dwoma renderami dokładają punkty do poprzedniego ruchu, a puszczenie przycisku zatwierdza ostatni kształt | kilka zdarzeń `pointermove` przed renderem; puszczenie zaraz po ruchu | zmiana z czytania kodu (obsługa czytała stan z ostatniego renderu); testy J zielone po zmianie, E `annotate` bez przebiegu |

## Dowody

Wszystko poniżej uruchomione na Mac Studio; lokalnie tylko czytanie i edycja źródeł (dyrektywa z 20.12).

1. Czerwony start (przed dyrektywą, lokalnie, 15:48): `/tmp/ade-t3-6517-media-logs/web-red-1.log` — 8 plików testów
   bez modułów, „Test Files 8 failed (8)”.
2. Mój scratch `/tmp/ade-t3-6517-media-S7fUck` (kopia `ade/web`, `node_modules` sklonowane z lustra tylko do odczytu),
   przebieg 1 (18:11): `bunx vitest run <14 plików> --maxWorkers=2` → 14 plików, 192 testy zielone
   (`logs/vitest-1.log`); `bunx oxfmt --check <38 plików>` → 8 do sformatowania, sformatowane (`logs/oxfmt-*-1.log`);
   `bunx oxlint <38 plików>` → 0 ostrzeżeń, 0 błędów (`logs/oxlint-1.log`).
3. Ten sam scratch, przebieg 2 (po nowych specach, poprawce klawiszy i ostatnich edycjach): `oxfmt --check` 42 plików
   → 3 nowe spece do sformatowania, po formatowaniu czysto (`logs/oxfmt-check-2.log`, `logs/oxfmt-check-5.log`);
   `oxlint` 42 plików → 0 ostrzeżeń, 0 błędów (`logs/oxlint-4.log`); `vitest` → 14 plików, 192 testy zielone
   (`logs/vitest-3.log`); `tsc --noEmit` zawężony do moich 42 plików i tego, co importują (650 plików) → wyjście 0
   (`logs/tsc-media-4.log`); sumy SHA-256 sprawdzonych plików równe lokalnym (`logs/sums-final.txt`); pełne
   `tsc --noEmit` → wyjście 1, 58 wierszy, żaden w moich plikach ani w plikach, które
   je montują — wszystkie w plikach innych wątków w toku (`broadcast`, `internationalization`, `mobile-*`,
   `settings-*`, `project-settings*`; przy stronie ustawień jedyny wiersz to cudzy test właściwości `sections`;
   `logs/tsc-full-2.log`).
4. Przebiegi głównego wątku na lustrze (wyniki podane mi w wiadomościach, logów nie czytałem): `studio-bind7c.log`
   229/232 (trzy czerwone poprawione), `studio-bind7f.log` — wszystkie testy `media` i `speech` zielone, `web10` —
   testy jednostkowe głosu i dyktowania zielone, `studio-bind10.log` — 533 z 534, jedyny czerwony
   `speech::models::tests::the_list_is_the_clis` (poprawiony potem w źródle), clippy — jeden błąd `speech/pcm.rs:20`
   (poprawiony potem w źródle).
5. Playwright: 29 testów w sześciu specach (`dictation` 5, `voice` 6, `voice-settings` 1, `media` 4, `annotate` 2,
   `window-snapshot` 11). Na Studio w przebiegu nav12 przeszły wszystkie 29. Pierwszy test odczytu na głos znalazł dwie dostępne dla czytnika strefy stanu. Doprecyzowano wybór komunikatu o braku tekstu i powtórzono wszystkie 6 testów głosu. Dodatkowo 2/2 w `voice-command.e2e.ts` z procesem CLI.

### Przebieg pakietu nav12

- Data: 2026-12-20, Studio, macOS arm64, osobne HOME.
- Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` i zmiany robocze, SHA-256 zestawienia źródeł `7231a5a2d66846dd4a8400765906e1c668d4407e8f8bd8d9a94222596a8169a4`. SHA-256 archiwum `3f9e75140695545d1ae444ec347bb18440c25cd9b1ed165e953c80b2e0300156`.
- Test: `studio-nav12first.log`, `studio-nav12serve.log`, ponowienie `studio-nav12envb.log` w katalogu `/tmp/ade-t3-6517.S7fUck`.
- Wynik: dictation 5/5, media 4/4, annotate 2/2, window-snapshot 11/11, voice 6/6, voice-settings 1/1, voice-command 2/2. Testy Tauri `studio-bind12.log` 539/539 dwukrotnie, w tym modele i przetwarzanie dźwięku. Źródła mediów w środowisku testowym są symulowane.

## Polecenia do odtworzenia na Studio

```
cd ade && cargo fmt --check
cd ade && cargo clippy -p ade-tauri --all-targets --locked -- -D warnings
cd ade && cargo test -p ade-tauri --locked            # na pierwszym planie: testy nagrywarek wysyłają SIGINT
cd ade/web && bun run fmt && bun run lint && bun run typecheck && bun run test
cd ade/web && ADE_APP=<zbudowana aplikacja> bunx playwright test \
  e2e/dictation.e2e.ts e2e/voice.e2e.ts e2e/voice-settings.e2e.ts e2e/media.e2e.ts e2e/annotate.e2e.ts \
  e2e/window-snapshot.e2e.ts                           # na pierwszym planie, z tego samego powodu
```

`voice-settings.e2e.ts` potrzebuje zbudowanego CLI (`cli/target/debug/agent` albo `ADE_AGENT_CLI`), bo komendy
kompozytora działają tylko w sesji `agent serve`. Żaden spec nie sięga do sieci: pod `ADE_FAKE_DICTATION` aplikacja
uruchamia wyłącznie `curl` z katalogu `ADE_MEDIA_TOOLS`.

## Realne braki

Nieudowodnione (kod jest, dowodu z prawdziwego uruchomienia nie ma):

- Ponowna kontrola formatowania i Clippy wszystkich plików Rust po integracji.
- Prawdziwy sprzęt: mikrofon z `ffmpeg` i z Apple Speech, `screencapture -v -l<id>`, `simctl recordVideo`,
  `adb screenrecord`, prawdziwe pobranie modelu z sieci (ścieżka sukcesu jest pokryta testami tylko krokami, na
  atrapie `curl`), dźwięk z `speechSynthesis`, dekodowanie WAV i wideo w CEF.
- Założenia speców, które pierwszy przebieg może obalić: role i nazwy pozycji biblioteki UI (select, switch, menu
  kontekstowe), rozmiar dopasowanego obrazu w podglądzie, obecność `speechSynthesis` w CEF przy starcie, przyjmowanie
  przez CEF syntetycznych zdarzeń wskaźnika na kanwie, fokus okna adnotacji po otwarciu z menu.

Niezrobione względem T3 Code:

- Dostawcy chmurowi STT/TTS i lokalne modele TTS; czyta wyłącznie głos systemu.
- „Read from here” oraz podświetlanie czytanego słowa w treści odpowiedzi (słowo jest tylko w pasku).
- Kółko, gest szczypania i przeciąganie w podglądzie obrazu (są przyciski i klawisze).
- Globalny skrót i dźwięk zrzutu okna; zrzut okna z tekstem dostępności jest tylko na Macu, na Linuksie nie ma zrzutu
  ani nagrania okna (brak integracji z kompozytorem okien); nagrywanie kart przeglądarki; narzędzia `device_*` dla
  agenta.
- Głos i nagrywanie na Windows; HEIC bez konwersji do JPEG (jest kafelek pliku).
- Skrót dyktowania nie jest wpięty w rejestr skrótów aplikacji (stały `Mod+Shift+D`, nadpisywalny właściwością).

Ograniczenia tego, co jest:

- Pobieranie modelu wymaga `curl`, nie sprawdza wolnego miejsca na dysku, a postęp strona odpytuje co sekundę.
- Po zabiciu aplikacji sygnałem (bez `Drop`) nagrywarek nikt nie kończy: `screencapture` i `screenrecord` kończą się
  same po swoim limicie, `simctl recordVideo` nagrywa do ręcznego przerwania.
- Testy nagrywarek-atrap wymagają, by SIGINT nie był ignorowany (uruchomienie na pierwszym planie).
- Kopie w Downloads dostają prawa `0600`; nazwa folderu Downloads nie jest lokalizowana na Linuksie.
- Akcje schowka („Copy image”, „Copy path”) nie mają testu e2e.
- Komponenty mają testy statycznego znacznika i modeli, bez testów DOM na poziomie jednostkowym; interakcje są tylko
  w specach Playwright.
