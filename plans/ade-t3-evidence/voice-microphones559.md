# Kolejność mikrofonów i próby nagrywania

Wiersze: VOX-08
Data: 2026-12-22
Rewizja: Studio macOS ARM64, robocze ADE 0.1.138.
Test: bun run e2e e2e/voice.e2e.ts -g VOX-08 oraz cargo test -p ade-tauri --locked --bin ade-tauri -- speech::
Wynik: 8/8 w zestawie głosowym CEF i 927/927 w zestawie Tauri. W grokTestsC559.log test priority_test_records_the_connected_microphone_without_starting_a_model potwierdził wybór wejścia :7 i zapis WAV bez uruchomienia silnika.

Podpisana aplikacja GrokWindow559.app, SHA-256 pliku ade-tauri `dd87e8e0f245ff3c353f4ec855e6be211ba77d58a63736d60e11d4be177ac941`. W ade/web/e2e/voice.e2e.ts zaliczono 8/8 przypadków CEF z filtrem `VOX-03|VOX-04|VOX-08|Voice page lists|model is fetched` (win559/vox08-1.log). Powtórzono też trzy instalacje rzeczywistego pliku GGML z VOX-03.

Test VOX-08 odnalazł dwa mikrofony testowe, dodał oba, zmienił kolejność i usunął jeden. Potwierdził zapis lokalny i ponowne otwarcie ustawień. Test mikrofonu kończy się sam po 10 sekundach i tworzy lokalny adres blob. Element audio załadował metadane. Nie pojawił się tekst z silnika testowego. Osobna próba transkrypcji dała oczekiwany tekst i usunęła odtwarzacz. Zamknięcie ustawień w trakcie kolejnego nagrania zwolniło wejście. Testy nie korzystały z fizycznego mikrofonu ani z danych użytkownika.

Test Rust audio_indices_are_resolved_against_current_devices (grokTestsB559.log) sprawdza aktualne indeksy AVFoundation, wybór kolejnego dostępnego źródła, pominięcie kamery i źródeł monitorujących PulseAudio. W 93/93 testach Vitest sprawdzono między innymi oczyszczanie i zachowanie preferencji. 14/14 testów tłumaczeń po dodaniu skanowania sekcji mikrofonów.

Kolejność obowiązuje dla lokalnego Whisper i nagrań ffmpeg na macOS i Linuksie (pactl). W razie braku wskazanych urządzeń aplikacja korzysta z domyślnego wejścia. Apple Speech pozostaje przy mikrofonie systemowym. Sprzętu i nagrywania pod Windows nie zweryfikowano.
