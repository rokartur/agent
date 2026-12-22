# Język dyktowania, dostępność silników i dźwięk w szkicu

Wiersze: SET-14, VOX-17, VOX-18

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio, nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki bez Iconly `7c0055ba6a2ff1cb0338e3c10b94629673630c665322419c8675303364cf90f8`, programu `1588fd9ededc97e8f607c21b2e9060f0b555be219023d7a5e7d02dbcbb5d44cd`.

Test: Playwright na spakowanej aplikacji z osobnym HOME. Odczyt dostępności silników na Studio bez nagrywania. Do symulowanych wypowiedzi, ciszy, odmowy uprawnień i generowania WAV użyto ADE_FAKE_DICTATION. Testy modeli używają lokalnych plików i zastępczego programu pobierającego. Logi w `/tmp/ade-663-ui`.

Wynik: Przeszło 14 prób w cfg683-voice2.log, po jednej w cfg683-engines.log i cfg683-restart.log oraz 53 testy Rust w cfg683speech.log.

- SET-14. W [teście /voice settings](../../ade/web/e2e/voice-settings.e2e.ts) voice_status podaje domyślnie auto. Po wybraniu języka polskiego settings.json i voice_status zawierają pl. Serwer rozmowy nie dostał dodatkowej wiadomości. W [teście transportu Whisper](../../ade/tauri/src/speech/whisper.rs) a_recording_becomes_text_through_the_server potwierdzono wysłanie pl wraz z dźwiękiem. Nie mierzono czasu ani trafności wykrywania języka.
- VOX-17. [Record audio](../../ade/web/e2e/voice.e2e.ts) po anulowaniu nie zostawia pliku. Stop and attach dołącza jeden plik z nagłówkiem RIFF/WAVE, zachowuje tekst szkicu, a ponowne dictation_audio zwraca „There is no recording to attach.”.
- VOX-18. [Testy kompozytora](../../ade/web/e2e/dictation.e2e.ts) porównują voice_status z dictation_available i widocznością przycisku. Aplikacja zwraca apple z wynikami na żywo i whisper bez nich. [Odczyt stanu Apple](../../ade/tauri/src/speech/apple.rs) sprawdza istniejącą zgodę, a o autoryzację prosi dopiero przy uruchomieniu. Próba odmowy potwierdza pełny błąd „microphone-blocked: Allow Microphone for Agent in System Settings, Privacy & Security.” oraz zachowanie szkicu.

Dodatkowo próba VOX-16 potwierdza przerwanie pierwszej sesji dyktowania po ponownym starcie i drugiej po anulowaniu. Obie kończą się bez wyniku. Nie oznaczono całego VOX-16, ponieważ próba nie rozpoznawała rzeczywistej mowy na urządzeniu Apple.

SET-14 pozostaje do sprawdzenia: brakuje pomiaru czasu i trafności automatycznego wykrywania języka.
