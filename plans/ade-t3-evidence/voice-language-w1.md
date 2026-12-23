# Język dyktowania z prawdziwym Whisperem

Wiersze: SET-14
Data: 2026-12-23
Rewizja: gałąź ade-w1-verify na bazie `4bb1b49a`, opis ustawienia z commita `41f5392e`, test z commita `d73df8eb`, tłumaczenia z `f7690473`, skrypt pomiaru z `4998de32`. ADE 0.1.138.

Test: `ade/web/e2e/voice.e2e.ts`, „SET-14: Whisper tells the language of a sentence, and a chosen one holds for a clip of a second”. Uruchamia go `ADE_E2E_LANGUAGE="<model>:<krótki WAV>:<długi WAV>"` z `TMPDIR=/tmp`.

Wynik: 1/1 w podpisanej aplikacji na Studio (macOS 27.3, Apple M1 Max).

Pliki użyte w próbie (SHA-256):

- `Agent.app/Contents/MacOS/ade-tauri`: `d0941c6e67dbea18979a343a949cc0412bd8e2a739b0e31585bccb435662386f`
- model `ggml-large-v3-turbo-q5_0.bin`, domyślny w programie: `394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2`, zgodny z sumą w `models.rs`
- model VAD `ggml-silero-v5.1.2.bin`, tylko w pomiarze czasu: `29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf`
- `whisper-server` z whisper.cpp 1.9.6

Symulowany był tylko mikrofon: `ffmpeg` podawał nagranie z syntezatora `say` (głosy Zosia i Samantha, 16 kHz, mono). Serwer, model i okno były prawdziwe. Ludzkiego głosu nie nagrywano.

## SET-14

Wiersz: SET-14
Data: 2026-12-23
Rewizja: jak wyżej

Test: jak wyżej oraz pomiar `whisper-server` poza oknem, z argumentami, których używa aplikacja:

```sh
ade/scripts/whisper-language.py ggml-large-v3-turbo-q5_0.bin ggml-silero-v5.1.2.bin /tmp/whisper-language
```

Skrypt zawiera wszystkie 22 zdania. Nagrania `pl1.wav` i `pl10.wav` z jego katalogu to krótki i długi WAV dla testu w oknie. Obecność opisu we wszystkich językach okna sprawdza `internationalization.test.ts`.

Wynik: Domyślne `auto` rozpoznaje dłuższe zdania i kosztuje około 0,2 s. Krótkie polskie nagrania bywają brane za rosyjskie, a wybrany język temu zapobiega.

Kroki w oknie: Ustawienia → Voice, silnik „Whisper (local model)”, „Test transcription” dla każdego nagrania.

Próba w oknie:

- Bez ustawienia `voice_status` podaje `auto`. Ośmiosekundowe polskie zdanie wróciło po polsku („wszystkie testy”).
- „Zapisz plik.” (1,16 s) przy `auto` wróciło jako „Запиши плик.”, czyli rozpoznane jako rosyjskie.
- Po wyborze Polish `settings.json` zawiera `pl`, a to samo nagranie wróciło jako „Zapisz plik”.
- Po wyborze English `settings.json` zawiera `en`, a nagranie nie wróciło już jako „Zapisz plik”.

Pomiar czasu, mediana 12 prób na przemian (Studio, 2026-12-23):

| Nagranie | `auto` | stały język | różnica |
| --- | --- | --- | --- |
| polski 0,62 s | 373 ms | 192 ms | 181 ms |
| polski 1,85 s | 404 ms | 217 ms | 187 ms |
| polski 8,07 s | 651 ms | 426 ms | 225 ms |
| angielski 0,65 s | 374 ms | 193 ms | 181 ms |
| angielski 1,66 s | 392 ms | 208 ms | 184 ms |
| angielski 7,34 s | 592 ms | 372 ms | 220 ms |

Wcześniejszy pomiar, na obciążonym komputerze, dał różnice od 181 do 250 ms.

Trafność `auto`, w obu pomiarach taka sama: angielski 11 z 11, polski 7 z 11. Cztery polskie nagrania o długości od 0,62 s do 1,65 s wróciły cyrylicą, z `pl` wszystkie cztery wróciły po polsku.

Usterka znaleziona i usunięta: ustawienie nie mówiło, ile kosztuje wykrywanie i kiedy się myli. Teraz opis pola Language to podaje, we wszystkich językach okna.

Trzy pierwsze przebiegi testu nie powiodły się przez samo środowisko: katalog domowy testu w `/var/folders` dał ścieżkę gniazda dłuższą niż dopuszcza system i `whisper-server` kończył się od razu. Stąd `TMPDIR=/tmp`.
