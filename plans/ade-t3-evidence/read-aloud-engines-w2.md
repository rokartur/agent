# Silnik czytania odpowiedzi

## VOX-10

Wiersz: VOX-10

Data: 2026-12-24

Rewizja: gałąź `ade-w2-voice`, commity `beb2da3b`, `28e8af4a` i `6ee8c623` (ostatni zmienia tylko CI), sprawdzone razem z VOX-11 (`3fb9c511`, `84cb9d5e`). Aplikacja 0.1.138. Późniejsze przebiegi: 0e5d347d i 1bd2e805 w CI, 5c428a19 na Studio.

- macOS arm64 (Mac Studio), podpisana paczka debug, program `ade-tauri` SHA-256 `c79ad89f90dab81354a24d2c6d29947df22101d41aa3566f781eca76d0cb003c`.
- Linux arm64 (Docker, bez sieci w fazie testu), paczka release `ADE-linux-aarch64.tar.gz` SHA-256 `ea5f322173de55a41bcd6cad65accfb510c768ba95545c52b160a37065ccead5`, program `ade-tauri` SHA-256 `e8137cd849cd92cdf30f5221935409c87eb739226c3fee383ac684fe52217a18`, zbudowana z tych samych źródeł przed commitem.

Wynik: częściowe. Głosy systemowe (macOS), modele lokalne i przypadek brzegowy działają na prawdziwych danych. Grok TTS, OpenRouter i ElevenLabs sprawdzono tylko z lokalnym serwerem zastępczym, bo prawdziwe wywołania wymagają płatnych kluczy właściciela.

Test: [`read-aloud-voices.e2e.ts`](../../ade/web/e2e/read-aloud-voices.e2e.ts), test `VOX-10/11` w [`voice.e2e.ts`](../../ade/web/e2e/voice.e2e.ts), [`read-aloud-sound.test.ts`](../../ade/web/src/read-aloud-sound.test.ts), [`voice-settings-reading.test.tsx`](../../ade/web/src/voice-settings-reading.test.tsx), testy Rust `speech::engine`, `speech::reading`, `speech::speaker` i `speech::voices` w `ade-tauri`.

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

### Po niezależnym przeglądzie

Przegląd wykazał, że proces silnika przyjmował sumę SHA-256 biblioteki z argumentu, a cała aplikacja miała uprawnienie `disable-library-validation`. Każdy program użytkownika mógł więc kazać jej wczytać własny kod z dostępem do mikrofonu. Poprawka to commity `8b85df2c` i `2ffad924`, sprawdzone na nowych paczkach:

- macOS arm64, podpisana paczka debug: `ade-tauri` SHA-256 `1e32ce3b7ad0ea2c816d9cdef6b64b8d8ec4abfab716149465884d96f3fa8b3d`, `ade-voice` SHA-256 `df25c57f9dcd71ac7a307dc6ab2f69b43db7524835d6065f69eb54a12fb3218b`.
- Linux arm64, paczka release `ADE-linux-aarch64.tar.gz` SHA-256 `e9a62da28102656920af4961c0db72dea73d63a13532f2f577e607acc1d3fda9`, program `ade-tauri` SHA-256 `306ab1056dcf28656cad886c1ff733496f9196387a2b6fbb20b21ae82cc29e76`.

1. Na macOS silnik uruchamia osobny program `ade-voice` w paczce. Tylko on ma `disable-library-validation` i nie ma innych uprawnień. `ade-tauri` ma `allow-jit`, `allow-unsigned-executable-memory` i `audio-input`, a symboli silnika w nim nie ma.
2. Powtórzenie ataku. `ade-voice` podpisany z hardened runtime i swoim uprawnieniem dostał bibliotekę, której konstruktor tworzy plik. Odpowiedział „The voice engine is not the published one.”, a z sumą podaną tak jak dawniej „No voice was named.”. Plik nie powstał ani razu.
3. Uprawnienie jest potrzebne: prawdziwa biblioteka nie wczytała się w tym samym programie z hardened runtime bez niego, a z nim przeczytała zdania Piperem i Pocket TTS Small na Metal.
4. Suma jest wpisana w program i obejmuje wszystkie pliki z `libs/`, nie tylko główny. Na Linuksie prawdziwe archiwum przeszło i Piper przeczytał zdanie (2,79 s dźwięku po 1,4 s), a jeden dopisany bajt w `libggml-base.so` zatrzymał silnik tym samym błędem.
5. Uszkodzony silnik da się naprawić. W teście z prawdziwymi modelami biblioteka została zmieniona na dysku. Czytanie skończyło się opisem „The voice engine on this device was damaged, so Agent removed it. Download the voice again in Settings → Voice.”, wiersz głosu dostał „Resume”, a po pobraniu samego silnika ten sam głos znów czytał.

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
- Po poprawkach z przeglądu, macOS: `read-aloud-voices` z prawdziwymi modelami 6/6, `voice` 20/20, `voice-destinations`, `voice-settings`, `dictation` i `linked-hosts` razem 15/15.
- Po poprawkach z przeglądu, Linux arm64: jedno pełne uruchomienie `dictation`, `read-aloud-voices`, `voice-destinations` i `voice` dało 32/33. Nie przeszedł test głosów w chmurze: po „Remove key” przycisk był nieaktywny dłużej niż 5 s i strona nie pokazała jeszcze braku klucza. Ten sam test, powtórzony na tej samej paczce, przeszedł 22 razy na 22 (najpierw 6, potem 16). Przyczyny nie ustalono; maszyna była wtedy obciążona innymi zadaniami.
- Po poprawkach z przeglądu: ade-tauri 1685 (3 pominięte), vitest 2956 (2 pominięte), `cargo fmt --check`, `clippy -p ade-tauri --all-targets -D warnings`, `tsc`, oxlint i oxfmt czyste. Testów ade-core nie powtarzano, bo ten kod się nie zmienił.
- Rust przed przeglądem: ade-tauri 1680 (3 pominięte, wymagają paczki i modeli), `ade` 270, ade-core 549 z 550. Nie przeszedł `the_installed_codex_prints_the_committed_schema`: na Studio jest nowszy Codex 0.180.0 niż schemat w repozytorium. Ta gałąź tego kodu nie zmienia. `cargo fmt --check` i `clippy -D warnings` czyste.
- Web: vitest 2956 (2 pominięte), `tsc`, oxlint i oxfmt czyste.

### Przebiegi z 2026-12-24

Testy `read-aloud-voices.e2e.ts` bez prawdziwych modeli: „a cloud voice reads replies once it has a key, and without one the settings say so, not the reading”, „the local voices are listed with their license, and none on this device leads to them”, „a sound output that hangs ends the reading with the reason, and the reply can be read again” i „the word timing is fetched and deleted in the settings, and one that does not work leaves the estimate”.

| System | Przebieg | Wynik |
|---|---|---|
| macOS 27.3 arm64, Studio | gałąź `ade-w5-proof`, kod aplikacji 5c428a19, podpisana paczka debug, `ade-tauri` SHA-256 `30a686679ba394fd4d811f5066e5b454bb28a96cf49284043337aeaef2969948` | 4/4 |
| Windows Server 2025 | 51465713445, kod 1bd2e805 | 4/4 |
| Ubuntu 24.04 x86-64 | 51427270660, rewizja 0e5d347d | 3/3; testu zawieszonego wyjścia jeszcze nie było |
| macOS 26 arm64 | 51427270660, rewizja 0e5d347d | 1/3 |

Dwa niepowodzenia na macOS w CI to test chmury i test Word timing: dźwięk się nie kończył, bo runner nie ma działającego wyjścia dźwięku. Od `d64558a9` test ma własne ciche wyjście, a aplikacja kończy czytanie powodem po 10 s bez ruchu dźwięku. Od `812acb2e` test czeka na koniec dźwięku do 60 s. Po tych zmianach macOS w CI jeszcze nie działał, a na Studio testy przeszły.

„VOX-10/11: local system voice selection and non-Latin words without native boundaries” z `voice.e2e.ts` przeszedł na trzech systemach: macOS i Ubuntu w 51427270660, Windows w 51465713445. Głos systemowy jest w nim zastępczy.

Ta sama paczka na Studio przeszła też trzy testy z prawdziwymi modelami, więc cały plik dał 7/7:

- „real local voices: one from a file the user has, one downloaded, read a reply”: Kokoro z „Use existing” przeczytał odpowiedź (2,25 s i 8,58 s dźwięku), a Pocket TTS Small, pobrany przez aplikację, dał 1,76 s i 6,80 s. Uszkodzony silnik został usunięty i pobrany od nowa.
- „the real word timing marks each word as it is heard, and estimates the ones not in Latin letters”: opis w [VOX-11](word-timing-w2.md#vox-11).
- „a real voice of the system, silent, reads a reply and tells its words”: Samantha z głośnością 0 zgłosiła każde słowo i koniec.

Windows x86-64, krok „Voices of the packaged app” przebiegu 51427270660: `a_built_app_reads_with_real_voices` pobrał audio.cpp i prawdziwe głosy, a spakowana aplikacja przeczytała nimi zdanie. Piper Lessac dał 2,77 s dźwięku, Pocket TTS Small 2,96 s i 2,80 s (dwa głosy), po 0,54–1,47 s, na Vulkan.

### Co było symulowane

- Grok TTS, OpenRouter i ElevenLabs: lokalny serwer zgodny z ich dokumentacją, podstawiony przez `ADE_VOICE_CLOUD`. Zwracał ton zamiast mowy.
- Systemowe okno wyboru pliku: ścieżkę podaje `ADE_FAKE_PICKED_VOICE_MODEL`.
- Dźwięk szedł do cichego wyjścia bez urządzenia, które samo odmierza czas, bo runner macOS w CI nie ma działającego wyjścia dźwięku. Testy sprawdzają długość i poziom dźwięku, nie to, czy brzmi dobrze. Zatrzymane wyjście udaje urządzenie, które się zawiesiło: po 10 s bez ruchu dźwięku czytanie kończy się powodem w pasku.
- Na Linuksie prawdziwe modele dostał sam silnik paczki, bez okna aplikacji.

### Czego nie sprawdzono

- Czytania głosami prawdziwego xAI (Grok TTS), OpenRouter i ElevenLabs. Potrzebuje płatnych kluczy właściciela.
- Paczki podpisanej certyfikatem i notaryzowanej. Hardened runtime sprawdzono na samym `ade-voice` z podpisem ad hoc.
- Głosu systemowego na Linuksie: kontener go nie ma.
- Głosu systemowego przy wyjściu dźwięku, które się zawiesiło: dla niego aplikacja nie ma tego limitu 10 s.
- Prawdziwych głosów systemowych na Windows i prawdziwych modeli lokalnych w oknie aplikacji na Windows i Linuksie.
- Prawdziwych modeli na Linuksie x86-64 i z kartą graficzną. Kokoro, Kitten TTS i Qwen3-TTS na Windows.
