# Nagranie WAV zamiast dyktowania

Wiersze: VOX-02
Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, macOS, podpisana McpApp559.app (SHA-256 481e820c801d29e72f4ecd5c7d95f828c585d1f3ad8e2add47e07110d3a3d23b) i strona mobilna z tego samego buildu. Tryb jest domyślnie wyłączony. Włącza się go na urządzeniu w Ustawienia → Głos.

- Playwright w CEF, e2e/voice.e2e.ts z filtrem VOX-02, 4/4. Tymczasowe domy, ADE_FAKE_DICTATION i lokalne procesy stdio. Model ACP z deklaracją audio i transportem obsługującym dźwięk otrzymał blok audio. Codex z kluczem API i wejściem audio dostał localAudio. Test odczytuje bajty po stronie protokołu i sprawdza RIFF/WAVE. Osobne próby dla modelu tekstowego ACP i zarządzanego konta ChatGPT z modelem reklamującym audio potwierdziły wstawienie tekstu do szkicu bez pliku. Zaliczone też dotychczasowe próby „Record audio attaches” i „the engine, the read-aloud speed”.
- Playwright mobilny Chromium na localhost, e2e/mobile-audio.e2e.ts, 1/1. Użytkownik włącza suwak na stronie Głos. MediaRecorder nagrywa strumień z oscylatora Web Audio. Anulowanie nic nie wysyła. Po zatrzymaniu kolejnej próby nagranie pojawia się jako załącznik WAV większy od nagłówka. Brak wywołania mikrofonu komputera i wysłania wiadomości do modelu. Poza bezpiecznym kontekstem HTTPS lub pętlą zwrotną przeglądarka nie oferuje nagrywania. Dla innych modeli w przeglądarce pozostaje dyktowanie klawiaturą urządzenia.
- 96/96 Vitest, w tym odrzucanie zwykłego HTTP spoza localhost i sprawdzenie nagłówków oraz próbek PCM. Rust na Studio zaliczył audio_requires_model_and_transport_support, audio_requires_an_api_key_account_and_explicit_modality i attachments_become_image_resource_and_link_blocks. Bez fizycznego mikrofonu i płatnych kont.

Test: Playwright w oknie ADE oraz Vitest na Studio, zakres opisany powyżej.

Wynik: Wymienione próby zakończyły się powodzeniem przy kontrolowanych źródłach dźwięku.
