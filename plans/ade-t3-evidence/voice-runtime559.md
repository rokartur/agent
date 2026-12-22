# Sterowanie lokalną transkrypcją Whisper

Wiersze: VOX-04

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, macOS ARM64.

Test: Podpisana aplikacja SkillGate559.app, SHA-256 pliku ade-tauri `f4de34ede5bce3dcf326efbcfc2613493e56c15bdab2437a6b5be846405a03dd`. W ade/web/e2e/voice.e2e.ts przeszło 6/6 prób CEF z filtrem `VOX-04|the engine, the read-aloud|VOX-02` (win559/voxr4-1.log). Ustawiono CPU, Immediately, przełączono transkrypcję strumieniową, zwolniono model, wyłączono dyktowanie i sprawdzono zapis ustawień po ponownym otwarciu ustawień. Kontrolne przypadki obejmują cztery ścieżki surowego nagrania oraz ustawienia odczytu. Próby korzystają z izolowanych katalogów i symulowanego silnika.

Wynik: Testy Rust w speech::whisper::runtime sprawdzają pominięcie wstępnego ładowania przy Immediately i jedną ponowną próbę z --no-gpu, przejęcie procesu z pamięci podręcznej oraz unieważnienie jego zwrotu po Unload now. Test streaming_reports_a_preview_then_replaces_it_with_the_final_transcript przeszedł na Studio w deviceTests559.log (873/873). Lokalny proces testowy obsługuje gniazdo Unix. Testy nie mierzą wydajności fizycznego GPU. GPU oznacza domyślny akcelerator whisper-server.

W wyborze Transcribe with można wyłączyć dyktowanie albo wskazać silnik lokalny. Nie potwierdzono zdalnych środowisk, dostawców chmurowych ani OAuth z VOX-01. Próby nie korzystały z płatnych usług ani prywatnych danych logowania.
