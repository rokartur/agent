# Silnik czytania odpowiedzi

## VOX-10

Wiersz: VOX-10

Data: 2026-12-23

Rewizja: gałąź `ade-w2-voice`, commity `beb2da3b`, `28e8af4a` i `6ee8c623` (ostatni zmienia tylko CI), sprawdzone razem z VOX-11 (`3fb9c511`, `84cb9d5e`). Aplikacja 0.1.138.

- macOS arm64 (Mac Studio), podpisana paczka debug, program `ade-tauri` SHA-256 `c79ad89f90dab81354a24d2c6d29947df22101d41aa3566f781eca76d0cb003c`.
- Linux arm64 (Docker, bez sieci w fazie testu), paczka release `ADE-linux-aarch64.tar.gz` SHA-256 `ea5f322173de55a41bcd6cad65accfb510c768ba95545c52b160a37065ccead5`, program `ade-tauri` SHA-256 `e8137cd849cd92cdf30f5221935409c87eb739226c3fee383ac684fe52217a18`, zbudowana z tych samych źródeł przed commitem.

Wynik: częściowe. Głosy systemowe (macOS), modele lokalne i przypadek brzegowy działają na prawdziwych danych. Grok TTS, OpenRouter i ElevenLabs sprawdzono tylko z lokalnym serwerem zastępczym, bo prawdziwe wywołania wymagają płatnych kluczy właściciela. Windows czeka na CI.

Test: [`read-aloud-voices.e2e.ts`](../../ade/web/e2e/read-aloud-voices.e2e.ts), test `VOX-10/11` w [`voice.e2e.ts`](../../ade/web/e2e/voice.e2e.ts), [`read-aloud-sound.test.ts`](../../ade/web/src/read-aloud-sound.test.ts), [`voice-settings-reading.test.tsx`](../../ade/web/src/voice-settings-reading.test.tsx), testy Rust `speech::reading`, `speech::speaker` i `speech::voices` w `ade-tauri`.

### Kroki i to, co pokazały

1. Wybór. Ustawienia → Głos → „Read aloud” → „Read with” ma głosy systemowe, głos lokalny, Grok TTS, OpenRouter, ElevenLabs i „Off”. „Off” usuwa przycisk czytania z odpowiedzi.
2. Głos systemowy (macOS, prawdziwy). Aplikacja przeczytała odpowiedź głosem Samantha z głośnością 0. Syntezator zgłosił każde słowo i koniec, a pasek czytania zniknął.
3. Chmura. Dla każdego z trzech dostawców strona pisze, dokąd idzie tekst. Klucz trafia do pęku kluczy, a w plikach domu testowego go nie ma. Wybór głosu i podgląd działają. Odpowiedź idzie w dwóch żądaniach (pierwsze zdanie osobno) na adres i z nagłówkiem z dokumentacji dostawcy, a odtwarzany dźwięk ma długość i poziom tego z serwera. Ponowne czytanie nie wysyła nic.
4. Przypadek brzegowy: brak klucza. Wybranie dostawcy bez klucza pokazuje w ustawieniach „There is no … API key yet, so it cannot read aloud.” i nie zmienia dotychczasowego głosu. Gdy klucz zniknie później, „Read aloud” otwiera to miejsce w ustawieniach. Pasek czytania się nie pojawia i serwer nie dostaje żadnego żądania. Sam program też odmawia, gdy strona zapyta go wprost. Klucz odrzucony przez dostawcę (401) daje opis bez treści odpowiedzi serwera.
5. Lista modeli lokalnych. Jest 12 modeli z rodzin Kokoro, Qwen3-TTS, Piper, Kitten TTS i Pocket TTS, każdy z językiem, licencją i rozmiarem. Brak modelu prowadzi do listy, a nieudane pobranie pokazuje powód w wierszu.
6. „Use existing” (macOS). Prawdziwy `kokoro.gguf` wskazany z dysku został rozpoznany po rozmiarze i SHA-256, przyjęty i ustawiony. Przeczytał odpowiedź (2,25 s i 8,58 s dźwięku).
7. Pobranie (macOS). Aplikacja sama pobrała Pocket TTS Small i przeczytała nim tę samą odpowiedź (1,60 s i 6,64 s). Potem usunęła Kokoro po drugim naciśnięciu.
8. Każda rodzina przez silnik paczki, zdanie „The parser is fixed, and all the tests pass.” na Linuksie bez sieci i karty graficznej oraz podobne zdania na macOS (Metal):

| Model | macOS: długość dźwięku | Linux: długość dźwięku i czas |
|---|---|---|
| Kokoro 82M | 3,20 s i 2,85 s | 3,17 s w 25,1 s; drugi głos 3,62 s w 28,9 s |
| Piper Lessac | 2,77 s | 2,79 s w 1,1 s |
| Kitten TTS Mini | 4,62 s i 4,14 s | 3,42 s w 19,0 s |
| Pocket TTS Small | 2,96 s | 3,04 s w 1,1 s |
| Qwen3-TTS 0.6B | 2,96 s i 3,52 s, po 5,9–8 s | 3,04 s w 55,4 s |

Czasy z Linuksa zawierają wczytanie modelu, na 4 rdzeniach maszyny obciążonej innymi zadaniami. Na macOS Piper i Pocket TTS pobrała aplikacja, a pozostałe trzy wzięła z podstawionego cache Hugging Face z prawdziwymi plikami. Test macOS szedł na wcześniejszej paczce `8a5e8b7de73a2654770097a4749966acd8b1d500d4e6576973e39448eb4c30f9` z tym samym kodem Rust.

### Pliki użyte naprawdę

| Plik | SHA-256 |
|---|---|
| audio.cpp `t3-2026.11.30`, `macos-arm64-metal.tar.gz` | `0951913d94916b74bae1d192bfd1a5abf88cff6bf28eec00fd20116c1e26ae08` |
| audio.cpp `t3-2026.11.30`, `linux-arm64-vulkan.tar.gz` | `0abd626817ef0bfed1496f27d0544053427e9168dc531d1d6a6813112fafa12c` |
| `kokoro-82m-q8_0.gguf` | `9a4ca6176460cdc8c7845b804c0bbe85a4791ee3ffff568a3fdadbb708c63f47` |
| `qwen3-tts-12hz-0.6b-base-q8_0.gguf` | `c7d0e6c9485a25ae1f6a4c0796f0023230a0051c44cbd2bd05d73770f2cce637` |
| `piper-en-us-lessac-medium-orig.gguf` | `12432fab389024e7f839fbc0d989afba46e74bf0d2fa75495642b3ae44a4b093` |
| `kitten-tts-mini-0.8-orig.gguf` | `485a50101b6c16e98c842f231780789d54136ffb07a6cacb33dc0735103274d7` |
| `english-18m-refl-f32.gguf` (Pocket TTS Small) | `f19bbf172c443ce63aaf22ce2d2fbabf45726cc48694c3c4904e8ec4a8661a3c` |

Qwen3-TTS 1.7B i sześciu dużych Pocket TTS nie uruchamiano w aplikacji.

### Licencje

Kokoro, Qwen3-TTS i Kitten TTS Mini: Apache-2.0. Pocket TTS i jego głosy: CC BY 4.0. Piper: MIT, ale głos Lessac powstał z nagrań licencjonowanych tylko do badań i wiersz o tym pisze. Nagrania LibriTTS-R dla Qwen3-TTS 0.6B: CC BY 4.0. audio.cpp: Apache-2.0, z eSpeak NG na GPL-3.0; pobiera go użytkownik, a treść jest w Ustawieniach → licencje. Kitten TTS 2 pominięto, bo jego licencja ogranicza przychód użytkownika.

### Wyniki uruchomień

- macOS: `read-aloud-voices.e2e.ts` z prawdziwymi modelami 6/6; `voice`, `voice-destinations` i `voice-settings` 24/24. Testy stron ustawień i `linked-hosts` 37/38: `project-settings` „a stale revision is refused at the review” nie przeszedł, bo aplikacja nie zamknęła się na czas. Powtórzony osobno cały plik przeszedł 8/8.
- Linux arm64: `dictation`, `read-aloud-voices`, `voice-destinations` i `voice` 33/33. Testy z prawdziwymi modelami w oknie aplikacji nie były tam włączone.
- Rust: ade-tauri 1680 (3 pominięte, wymagają paczki i modeli), `ade` 270, ade-core 549 z 550. Nie przeszedł `the_installed_codex_prints_the_committed_schema`: na Studio jest nowszy Codex 0.180.0 niż schemat w repozytorium. Ta gałąź tego kodu nie zmienia. `cargo fmt --check` i `clippy -D warnings` czyste.
- Web: vitest 2956 (2 pominięte), `tsc`, oxlint i oxfmt czyste.

### Co było symulowane

- Grok TTS, OpenRouter i ElevenLabs: lokalny serwer zgodny z ich dokumentacją, podstawiony przez `ADE_VOICE_CLOUD`. Zwracał ton zamiast mowy.
- Systemowe okno wyboru pliku: ścieżkę podaje `ADE_FAKE_PICKED_VOICE_MODEL`.
- Strona była wyciszona. Testy sprawdzają długość i poziom dźwięku, nie to, czy brzmi dobrze.
- Na Linuksie prawdziwe modele dostał sam silnik paczki, bez okna aplikacji.

### Czego nie sprawdzono

- Prawdziwych wywołań xAI, OpenRouter i ElevenLabs.
- Windows: testy są przygotowane, ale nie zostały uruchomione. Krok „Voices of the packaged app” w `tauri.yml` czyta prawdziwym Piperem i Pocket TTS, a `read-aloud-voices.e2e.ts` sprawdza stronę.
- Głosu systemowego na Linuksie: kontener go nie ma.
- Procesorów x86-64 i karty graficznej na Linuksie.
