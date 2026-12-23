# Lokalne modele rozpoznawania mowy

## VOX-03

Wiersz: VOX-03

Data: 2026-12-23

Rewizja: gałąź `ade-w2-voice`, commity `1bc8ede4`, `78377c17` i `2ba5e16f` (ostatni zmienia tylko CI). Aplikacja 0.1.138.

- macOS arm64 (Mac Studio), podpisana paczka debug, program `ade-tauri` SHA-256 `f0a37d0bcd080637a8aa5aabc71f77ca6d76b36741b81a99b40b8aa2f67c9507`.
- Linux arm64 (Docker, bez sieci w fazie testu), paczka release `ADE-linux-aarch64.tar.gz` SHA-256 `ded91c9e424655ad88a8d8eee6cdd4b8f9eb06e0e07880e3e7d9576ea75aa66f`, program `ade-tauri` SHA-256 `1aa0b57d1c9613f715e4bd9052b688e4fe578dfc87a0521c5d00fac4095dc4eb`, zbudowana z tych samych źródeł przed commitem.

Wynik: spełnione na macOS arm64 i Linuksie arm64, razem z przypadkiem brzegowym. Windows czeka na CI.

Test: [`voice.e2e.ts`](../../ade/web/e2e/voice.e2e.ts) (testy `VOX-03`), [`voice-settings.test.tsx`](../../ade/web/src/voice-settings.test.tsx), testy Rust `speech::transcriber`, `speech::models` i `speech::tests` w `ade-tauri`.

### Kroki i to, co pokazały

1. Katalog. Ustawienia → Głos → „Local models” pokazują 54 modele: 32 Whisper, 13 Parakeet, 4 Canary i 5 Moonshine. Wiersz podaje języki, licencję, rozmiar, szybkość i dokładność.
2. Filtr języków. Szwedzki zostawia z sześciu sprawdzanych modeli `tiny`, `parakeet-tdt-0.6b-v3` i `canary-1b-v2`, a ukrywa `small.en`, `canary-180m-flash` i `moonshine-tiny`. Francuski dodaje `canary-180m-flash`.
3. Wybór i `speechModelId`. Wybranie Moonshine albo Canary zapisuje wybór w ustawieniach aplikacji. Plik `settings.json` CLI pozostaje taki sam, więc `/voice` nadal używa swojego modelu Whisper, a aplikacja nie pozwala tego modelu usunąć. Wybór przetrwał restart. Wybranie modelu Whisper zmienia `voice_model` i znów obowiązuje w obu programach.
4. Język, którego model nie zna. Strona pisze, że `moonshine-tiny` słyszy tylko angielski, a `canary-180m-flash` nie zna wybranego szwedzkiego i słucha angielskiego. Polski jest przy Canary nieaktywny na liście języków, a tłumaczenie na angielski jest dostępne tylko przy modelach, które je mają.
5. Pobieranie i praca prawdziwych modeli (macOS). Aplikacja sama pobrała z Hugging Face `moonshine-tiny`, `canary-180m-flash` i `parakeet-tdt_ctc-110m`, sprawdziła je i każdym rozpoznała nagranie „This is a test of the local speech recognition system”. „Unload now” zakończyło proces modelu, a następne nagranie uruchomiło go ponownie. `PATH` testu nie zawierał `whisper-server`.
6. Cache Handy i Hugging Face oraz „Use existing”. Prawdziwe `ggml-tiny-q5_1.bin` i `moonshine-tiny-Q8_0.gguf` zostały przyjęte z każdego z trzech źródeł, a SHA-256 zapisanej kopii zgadzał się z katalogiem. Przy źródłach z cache aplikacja nie miała `curl`, więc nie mogła pobrać pliku.
7. Przypadek brzegowy. `parakeet.onnx`, folder `ParakeetEncoder.mlmodelc` (Core ML) i `canary.safetensors` (MLX) kończą się komunikatem „Use a model of the list: a Whisper GGML .bin file, or a Parakeet, Canary or Moonshine .gguf file. Core ML, ONNX and MLX models cannot be imported here.”. Model w użyciu się nie zmienia, a katalog modeli nie powstaje.
8. Silnik spakowanej aplikacji, pytany bezpośrednio przez jego potoki, na macOS (wcześniejsza paczka `09019fc8…81eb2f8`, z tym samym silnikiem) i w paczce Linux w kontenerze bez sieci. Moonshine tiny i streaming tiny, Canary 180m flash, Parakeet 0.6b v3 i 110m oraz Whisper tiny-q5_1 zwróciły poprawny tekst angielski. Parakeet v3 zwrócił po polsku „Sprawdź testy w katalogu i popraw błąd w parserze.”, a Canary przetłumaczyło niemieckie zdanie na angielski. Język spoza modelu i brak pliku dają opisany błąd, a proces kończy się kodem 0.
9. Długie nagranie (macOS). Na 48 s różnych zdań po angielsku (155 słów) odsetek błędnych słów wyniósł od 1,3% (Canary, Parakeet 110m) do 3,9% (Whisper tiny-q5_1) i żaden model nie zgubił końca. Na sztucznym nagraniu z 12 prawie identycznymi zdaniami `moonshine-streaming-tiny` pominął jedno zdanie na obu systemach.

### Modele użyte naprawdę

| Plik | SHA-256 |
|---|---|
| `moonshine-tiny-Q8_0.gguf` | `2fd348d7b38f97d309cc3ec6848f3f57f537b80244950f07d2637e463f95a3a1` |
| `moonshine-streaming-tiny-Q8_0.gguf` | `930e4622ad3a24158b91406c30c977fa6a26b34cb32d6ac3e57cfb23383a869e` |
| `canary-180m-flash-Q8_0.gguf` | `f942ab746040b531a29ab78ca3afc8dc9564efd8e4c942b5541e53644be9c408` |
| `parakeet-tdt_ctc-110m-Q8_0.gguf` | `7dd44c74a331d788a4e5f8b16913b3feb29ced22cf5613aad0e0f6cd30516296` |
| `parakeet-tdt-0.6b-v3-Q8_0.gguf` | `5859f77944efcd8eafa23a6350731960b2b55b2203df51f319665c807d802cc7` |
| `ggml-tiny-q5_1.bin` | `818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7` |

Pozostałych modeli z listy nie pobierano. Ich rozmiary i SHA-256 pochodzą z metadanych repozytoriów.

### Licencje

Silnik `transcribe-cpp` 0.6.0 i dołączone do niego ggml, miniz i Silero VAD: MIT; treść jest w Ustawieniach → licencje. Whisper i angielskie Moonshine: MIT. Canary i Parakeet: CC BY 4.0, poza `parakeet-unified-en-0.6b` i `multitalker-parakeet-streaming-0.6b-v1`, które mają NVIDIA Open Model License.

### Wyniki uruchomień

- Po poprawkach z niezależnego przeglądu, które w tym silniku przeniosły tylko funkcję kończącą proces (commit `8b85df2c`, paczki z [VOX-10](read-aloud-engines-w2.md#po-niezależnym-przeglądzie)): `voice.e2e.ts` 20/20 na macOS i 20/20 na Linuksie arm64, bez testów prawdziwych modeli w oknie. `a_built_app_transcribes_speech_with_real_models` na paczce macOS przeszedł z Moonshine tiny i Whisper tiny-q5_1.
- macOS: `voice.e2e.ts` z włączonymi testami prawdziwych modeli 29/29; `voice-settings`, `voice-destinations`, `dictation` i `voice-command` 14/14. Testy stron ustawień i `linked-hosts` przeszły na wcześniejszej paczce `ae5bfaa3…321fd41`, 47/47 razem z powyższymi czterema.
- Linux arm64: `voice.e2e.ts` 20/20. Testy pobierania i importu prawdziwych plików nie były tam włączone.
- Rust: ade-tauri 1657 (1 pominięty, wymaga paczki i modeli), ade-core 550, `ade` 270. `cargo fmt --check` i `clippy -D warnings` czyste. Test pominięty domyślnie, `a_built_app_transcribes_speech_with_real_models`, przeszedł osobno na macOS z sześcioma modelami z tabeli i nagraniem `jfk.wav`.
- Web: vitest 2931 (2 pominięte), `tsc`, oxlint i oxfmt czyste.
- Wcześniej jeden test Rust nie przeszedł: wybranie Moonshine przepisywało `settings.json` CLI, choć żaden klucz się nie zmieniał. Poprawiono kod i powtórzono całość. Pierwsza budowa na Linuksie skończyła się brakiem pamięci przy limicie 7 GB; przy 10 GB przeszła.

### Co było symulowane

- Mikrofon: zastępczy `ffmpeg` z nagraniem z `say`.
- Systemowe okno wyboru pliku: ścieżkę podaje `ADE_FAKE_PICKED_VOICE_MODEL`.
- W testach katalogu i odrzucania (punkty 1–4 i 7) pliki modeli i tekst transkrypcji były zastępcze.
- Na Linuksie prawdziwe modele dostał sam silnik paczki, bez okna aplikacji.

### Czego nie sprawdzono

- Windows: testy są przygotowane, ale nie zostały uruchomione. Krok „Speech models of the packaged app” w `tauri.yml` rozpoznaje nagranie prawdziwym Moonshine i Whisperem w paczce, a `voice.e2e.ts` sprawdza stronę.
- Procesorów x86-64. Modele potrzebują AVX2; bez niego aplikacja ma pokazać „This model needs a processor with AVX2.”, ale nie sprawdzono tego na takim komputerze.
