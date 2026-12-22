# Modele lokalne i wybór pliku

VOX-03 częściowo. Studio, 2026-12-22.

VoiceKit559.app, SHA-256 pliku ade-tauri `279d40a21056aeca67db931cfb89d920dbffdffd5db6224099c51368f00f70ae`. Na Studio pobrano tylko publiczny plik ggml-tiny-q5_1.bin z katalogu whisper.cpp (32 152 673 bajty, SHA-256 `818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7`). Nie dodano go do repozytorium.

* 4/4 prób VOX-03 z ade/web/e2e/voice.e2e.ts w win559/vox03-2.log. Włączono opcjonalne przypadki zmienną ADE_E2E_GGML_TINY wskazującą pobrany plik. Każda próba miała oddzielny katalog domowy. Osobno sprawdzono przycisk Use existing z kontrolowaną odpowiedzią okna wyboru, ścieżkę Handy oraz migawkę Hugging Face. Sprawdzono skrót pliku w ~/.agents/models i wybór w konfiguracji CLI. Dla języka polskiego zniknął model angielski. Plik ONNX wywołał komunikat o niezgodnym formacie i nie zmienił aktywnego modelu.
* W tym samym przebiegu przeszły próby błędnego pobrania i ustawień czasu zwalniania modelu. Próba klawiatury odtwarzała wyścig przywracania fokusu po zamknięciu selektora języka. Test po poprawce czeka na ukrycie opcji, potem odtwarza obie kombinacje Ctrl+D. 2/2 na tej samej wersji aplikacji, win559/vox03-6.log.
* 923/923 testów Rust w updateTests559.log, w tym odrzucanie zmienionej sumy, anulowanie, ochrona istniejącego pliku i odrzucanie formatów Core ML, ONNX i MLX. 32/32 Vitest ustawień i wyszukiwarki.

Obsługiwane są zgodne pliki GGML z katalogu Whisper. Brak silników Parakeet, Canary i Moonshine. Nie zweryfikowano ręcznej obsługi systemowego okna wyboru.

## Klawiatura na liście modeli

Wiersz: PKEY-13
Data: 2026-12-21
Rewizja: Studio macOS ARM64, Plug559.app z roboczego ADE. Kolejna próba wyboru modelu w Switch559.app 22 grudnia.
Test: bun run e2e e2e/voice.e2e.ts -g 'Voice page lists|model is fetched'. Dziennik Studio /tmp/ade-622-47a0/chat559/voice13b/log.
Wynik: 2/2 w 32,3 s. Strzałki przenoszą fokus między wierszami, Escape wraca do filtra lub odwołuje usuwanie. Enter wybiera pobrany model albo uruchamia pobieranie. Ctrl+D na używanym modelu zachowuje plik i pokazuje „In use: pick another model first”. Po zmianie modelu dopiero drugie Ctrl+D usuwa plik. Podczas pobierania para Ctrl+D odwołuje transfer.
