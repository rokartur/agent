# Odfiltrowanie ciszy i oczyszczanie transkrypcji

Wiersze: VOX-07
Data: 2026-12-22
Rewizja: Studio macOS ARM64, robocze ADE 0.1.138.
Test: bun run e2e e2e/voice.e2e.ts -g VOX-07, cargo test -p ade-tauri --locked --bin ade-tauri -- speech::
Wynik: 6 scenariuszy w oknie zakończonych powodzeniem, w tym 1 z lokalnym Whisper i Silero.

Podpisana Switch559.app, SHA-256 pliku ade-tauri `e2b7b2c6ea56fc2e3779334e502b10e33b8e82b23822be73fbc8d103d2125bbb`. W ade/web/e2e/voice.e2e.ts przeszło 5/5 prób z filtrem `VOX-07|VOX-08|VOX-04|Voice page lists` (win559/vox07-1.log), potem 1/1 dodatkowa próba z działającym silnikiem Whisper (win559/vox07-live1.log).

* Próba z rzeczywistym silnikiem użyła ADE_E2E_GGML_TINY, ADE_E2E_SILERO oraz ADE_E2E_SPEECH_WAV. Zastąpiono tylko wejście ffmpeg nagraniem syntetycznym z macOS say (Samantha, WAV PCM 16 kHz mono). Po wybraniu Apple Speech oba filtry były wyłączone. Wybrano lokalny Whisper, CPU i Silero. W aplikacji pojawił się pełny tekst „This is a test of the local speech recognition system.”, po czym zwolniono model. W osobnej próbie na gnieździe Unix whisper-server wykrył jeden odcinek mowy długości 3,04 s.
* Przetestowano instalację Silero VAD (ggml-silero-v5.1.2.bin, 885098 bajtów, SHA-256 `29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf`) z kontrolowaną odpowiedzią curl i rzeczywistymi bajtami modelu. Po wyłączeniu filtra zapisano wybór. Aplikacja używa zweryfikowanego pliku współdzielonego z CLI. W przypadku jego braku udostępnia przycisk instalacji.
* Test oczyszczania symulował lokalne odpowiedzi Ollama. Sprawdzono pomijanie modeli chmurowych, usuwanie wypełniaczy, zachowanie słowa poprawki, instrukcje, wynik, przycisk Skip i zachowanie pierwotnego tekstu przy błędzie. Nie kontaktowano się z rzeczywistym serwerem Ollama. Czyszczenie modelem wymaga ręcznego wyboru lokalnego modelu GGUF. Nie sprawdzono jakości generacji modelu językowego.
* 113/113 Vitest po wydzieleniu reguł Apple Speech, w tym słownik stosowany tylko z czyszczeniem, anulowanie, błąd i ignorowanie opóźnionego wyniku po Skip. Wersja Switch559 zawiera wcześniejszą równoważną implementację tych reguł. Rust 928/928 w grokTestsD559.log, w tym lista lokalnych modeli i argumenty --vad i -vm procesu Whisper.
