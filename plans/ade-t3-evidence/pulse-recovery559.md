# Odzyskiwanie wejścia mikrofonu

Wiersze: WIN-29

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio, macOS ARM64, pulseTests559.

Test: cargo test -p ade-tauri --locked --bin ade-tauri -- speech::whisper::tests. Dziennik szerszej serii /tmp/ade-622-47a0/pulseTests559.log, testy pulse_restarts_its_own_empty_capture_once_and_keeps_the_device, pulse_respects_cancel_denial_recorded_bytes_and_one_retry_limit oraz a_refused_microphone_is_reported_and_ends_the_recording.

Wynik: 1207/1207 wybranych testów Tauri. Podproces testowy odmówił połączenia i zakończył się. Drugi otrzymał to samo urządzenie i zwrócił prawidłowy WAV. Ponowny błąd zakończył próbę. Anulowanie, dane w nagraniu oraz odmowa uprawnień wykluczyły ponowienie. Odmowa zwróciła błąd z instrukcją, potem zdarzenie Stopped. Pliki robocze zniknęły.

W T3 Code 0.1.18-nightly.20261220.6517 pliki ElectronAudio.ts i web/src/speech/requestMicrophone.ts ograniczają odzyskiwanie do własnego procesu audio na Linuksie. Nie ma podnoszenia uprawnień ani restartowania systemowego audio macOS. W ADE procesem przechwytującym jest ffmpeg. Na Studio użyto skryptów zamiast ffmpeg i wstrzyknięto ścieżkę ponowienia jak na Linuksie. Próba nie obejmuje fizycznego mikrofonu ani rzeczywistego serwera PulseAudio.

WIN-29 pozostaje do sprawdzenia: brakuje próby na Linuksie z prawdziwym serwerem dźwięku i mikrofonem.
