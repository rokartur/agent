# Język dyktowania z prawdziwym Whisperem

Wiersze: SET-14
Data: 2026-12-23
Rewizja: gałąź ade-w1-verify na bazie `4bb1b49a`, opis ustawienia z commita `41f5392e`, test z commita `d73df8eb`. ADE 0.1.138.

Test: `ade/web/e2e/voice.e2e.ts`, „SET-14: Whisper tells the language of a sentence, and a chosen one holds for a clip of a second”. Uruchamia go `ADE_E2E_LANGUAGE="<model>:<krótki WAV>:<długi WAV>"` z `TMPDIR=/tmp`.

Wynik: 1/1 w podpisanej aplikacji na Studio (macOS 27.3, Apple M1 Max).

Pliki użyte w próbie (SHA-256):

- `Agent.app/Contents/MacOS/ade-tauri`: `6354825d2f84ad6ebf3535868360c8e83f719abac41f4a98ccfc73590219b05b`
- model `ggml-large-v3-turbo-q5_0.bin`, domyślny w programie: `394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2`, zgodny z sumą w `models.rs`
- model VAD `ggml-silero-v5.1.2.bin`, tylko w pomiarze czasu: `29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf`
- `whisper-server` z whisper.cpp 1.9.6

Symulowany był tylko mikrofon: `ffmpeg` podawał nagranie z syntezatora `say` (głosy Zosia i Samantha, 16 kHz, mono). Serwer, model i okno były prawdziwe. Ludzkiego głosu nie nagrywano.

## SET-14

Wiersz: SET-14
Data: 2026-12-23
Rewizja: jak wyżej

Test: jak wyżej oraz pomiar `whisper-server` poza oknem, z argumentami, których używa aplikacja.

Kroki w oknie: Ustawienia → Voice, silnik „Whisper (local model)”, „Test transcription” dla każdego nagrania.

Wynik w oknie:

- Bez ustawienia `voice_status` podaje `auto`. Ośmiosekundowe polskie zdanie wróciło po polsku („wszystkie testy”).
- „Zapisz plik.” (1,16 s) przy `auto` wróciło jako „Запиши плик.”, czyli rozpoznane jako rosyjskie.
- Po wyborze Polish `settings.json` zawiera `pl`, a to samo nagranie wróciło jako „Zapisz plik”.
- Po wyborze English `settings.json` zawiera `en`, a nagranie nie wróciło już jako „Zapisz plik”.

Pomiar czasu, mediana 12 prób na przemian, na obciążonym Studio:

| Nagranie | `auto` | stały język | różnica |
| --- | --- | --- | --- |
| polski 0,62 s | 387 ms | 204 ms | 183 ms |
| polski 1,85 s | 422 ms | 238 ms | 184 ms |
| polski 8,07 s | 781 ms | 562 ms | 219 ms |
| angielski 0,65 s | 404 ms | 215 ms | 189 ms |
| angielski 1,66 s | 395 ms | 214 ms | 181 ms |
| angielski 7,34 s | 637 ms | 387 ms | 250 ms |

Trafność `auto`: angielski 11 z 11, polski 7 z 11. Cztery polskie nagrania o długości od 0,62 s do 1,65 s wróciły cyrylicą, z `pl` wszystkie cztery wróciły po polsku.

Usterka znaleziona i usunięta: ustawienie nie mówiło, ile kosztuje wykrywanie i kiedy się myli. Teraz opis pola Language to podaje, także po polsku.

Dwa pierwsze przebiegi testu nie powiodły się przez samo środowisko: katalog domowy testu w `/var/folders` dał ścieżkę gniazda dłuższą niż dopuszcza system i `whisper-server` kończył się od razu. Stąd `TMPDIR=/tmp`.
