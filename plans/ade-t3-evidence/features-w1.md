# Obrazy, PDF, wideo i strony w jednej sesji

Wiersze: DOC-05
Data: 2026-12-23
Rewizja: gałąź ade-w1-verify na bazie `4bb1b49a`, commity `4e843a3a` i `ddf939b7`. ADE 0.1.138, Agent CLI 0.1.159.

Test: `ade/web/e2e/serve-events.e2e.ts`, „DOC-05 one session draws with image_model, reads a PDF, a video and a web page, and shows a page in the browser”.

Wynik: 1/1 na macOS 27.3 ARM64 i 1/1 na Ubuntu 24.04.5 ARM64 w kontenerze bez sieci. Obok przeszedł TOOL-28 (macOS, `ADE_VIDEO_E2E=1`) i reszta pliku.

Pliki użyte w próbach (SHA-256):

- macOS, `Agent.app/Contents/MacOS/ade-tauri`: `6354825d2f84ad6ebf3535868360c8e83f719abac41f4a98ccfc73590219b05b`
- macOS, `cli/target/debug/agent`: `87d4c00d2d26294eb751d24c6fc62b8ae535182da5017c9c6bfc5a31324f8844`
- Linux, `ADE-linux-aarch64.tar.gz`: `9442a79a6c1a6f81f19f223b746820468be726e9ff1078f7a92ee822aa5f4a6d`
- Linux, `cli/target/debug/agent`: `3ad32312a7b255607a074360d63c71e4a32fe3767abbc6eaab5d78ae8443776c`

Prawdziwe były CLI, okno, przeglądarka w aplikacji, `pdftotext` (26.12.0 i 24.02.0) oraz `ffmpeg` (9.1 i 6.1.1). Symulowane były model (przygotowane odpowiedzi), login ChatGPT i jego usługa obrazów (lokalny serwer) oraz strona z sieci (lokalny serwer za proxy, bo WebFetch odmawia adresów lokalnych).

## DOC-05

Wiersz: DOC-05
Data: 2026-12-23
Rewizja: jak wyżej

Test: jak wyżej. Testy składników: `image_generate_writes_the_png_and_attaches_it`, `api::images`, `tools::page`, `tools::pdf` (35 z sąsiadami, wszystkie zaliczone).

Wynik: Wszystkie pięć narzędzi zadziałało w jednej sesji, na macOS i Linuksie. Każde wywołanie ma swoją kartę w rozmowie. Usługa obrazów ChatGPT była lokalną atrapą.

Kroki, wszystkie w jednej sesji:

- ImageGenerate: jedno żądanie do `/codex/images/generations` z kontem loginu i modelem `gpt-image-1.5` z `image_model`. Plik `art/logo.png` ma dokładnie te bajty, które oddała usługa, a model dostał obraz.
- Read: PDF ze stronami `2-3` oddał tekst stron 2 i 3, bez strony 1.
- Video: klip z napisami oddał tekst napisów i klatkę JPEG.
- WebFetch: treść artykułu ze strony.
- Page: strona „Orchard report” otworzyła się w przeglądarce w oknie, z podaną treścią.

Karta ImageGenerate pokazuje ścieżkę pliku, bez podglądu obrazu.

Usterka znaleziona i usunięta: pierwsza zmiana pliku w każdym nowym projekcie (Write, Edit, ImageGenerate) dawała czerwony komunikat „File snapshot failed … not a git repository”. Program pytał magazyn migawek o plik, zanim go utworzył. Test jednostkowy: `a_project_without_a_store_yet_already_knows_what_it_leaves_out`.

Nie sprawdzono: prawdziwej, płatnej usługi obrazów ChatGPT oraz Windows, gdzie test się pomija.
