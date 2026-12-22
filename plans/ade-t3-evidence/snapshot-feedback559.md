# Efekty przechwytywania okien

Wiersze: VOX-15
Data: 2026-12-22
Test: bun run e2e e2e/window-snapshot.e2e.ts -g VOX-15
Wynik: 1/1 w oknie z symulowanym źródłem przechwytywania.
Rewizja: Studio macOS ARM64. Podpisana Market559.app, SHA-256 ade-tauri `09682d86c27fb5188068496f66e3d9e78098849cb59626ae1b301c63c755e945`.

* 1/1 CEF w ade/web/e2e/window-snapshot.e2e.ts (win559/vox15-1.log). Menu dołączyło zrzut wskazanego okna. Web Audio utworzyło pojedynczy bufor 120 ms dla Pop, 180 ms dla Click i żadnego dla Off przy sukcesie oraz błędzie. Próba przejęła start odtwarzania, żeby zachować ciszę na Studio.
* Monitorowano rzeczywisty element miniatury i jego usunięcie po animacji. Gdy system prosi o ograniczenie ruchu oraz po wyłączeniu animacji, miniatura nie pojawiła się. Osobno wyłączono dołączanie tekstu dostępności i potwierdzono, że notatka zawiera wyłącznie etykietę okna.
* Flaga błysku wskazała wybrane okno 42, po jej wyłączeniu kolejny zrzut nie wywołał błysku. Kontrolowana atrapa ADE_MEDIA_TOOLS zapisuje żądanie błysku zamiast odczytywać pulpit i wyświetlać panel. Rzeczywistej pozycji i jasności panelu NSPanel nie oceniano. Na macOS panel jest nieaktywny, przepuszcza kliknięcia i znika po 135 ms.
* 74/74 Vitest ustawień, tłumaczeń, modeli, preferencji i wyciszenia. tsc i oxlint bez błędów. 930/930 testów Tauri w snapTestsB559.log. Kamera pochodzi z przypiętego submodułu Iconly.

VOX-15 pozostaje do sprawdzenia: brakuje próby prawdziwego błysku na ekranie.
