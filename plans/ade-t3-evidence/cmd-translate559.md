# Język dyktowania i tłumaczenie

Wiersze: VOX-05
Data: 2026-12-22
Rewizja: ADE 0.1.138, Studio macOS ARM64, SHA-256 LinkedApp559.app `fffc82874d9d9c2602c59d9822383388874da6ae7f3cdd1d757582da30fcfca7`.
Test: W ade/web uruchomiono `bunx playwright test e2e/voice.e2e.ts -g 'the Voice page lists|the engine, the read-aloud speed'`, a w ade/tauri m.in. `speech::whisper::tests::a_recording_becomes_text_through_the_server` w translatecheck559.log.
Wynik: 2/2 E2E, 106/106 Vitest i 593/593 wybrane testy Rust. Włączono tłumaczenie w modelu tiny. Po wyborze base.en przełącznik i nieobsługiwane języki stały się niedostępne, a ustawienia CLI zachowały poprzedni wybór do jawnej zmiany. Tłumaczenie dotyczy lokalnych wielojęzycznych modeli Whisper z wyjątkiem Turbo. Test z zastępczym serwerem potwierdził argument `--translate`, język źródłowy pl oraz przesłanie WAV przez gniazdo lokalne. Opcję potwierdzono w pomocy zainstalowanego whisper-server. Nie oceniano jakości przekładu.
