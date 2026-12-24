# Word timing: słowo zaznaczone, gdy je słychać

## VOX-11

Wiersz: VOX-11

Data: 2026-12-24

Rewizja: gałąź `ade-w2-voice`, commity `3fb9c511`, `84cb9d5e` i `9cfab54c` (ostatni zmienia tylko CI). Aplikacja 0.1.138. Późniejsze przebiegi: 0e5d347d i 1bd2e805 w CI, 5c428a19 na Studio.

- macOS arm64 (Mac Studio), podpisana paczka debug, program `ade-tauri` SHA-256 `c79ad89f90dab81354a24d2c6d29947df22101d41aa3566f781eca76d0cb003c`.
- Linux arm64 (Docker, bez sieci w fazie testu), paczka release `ADE-linux-aarch64.tar.gz` SHA-256 `ea5f322173de55a41bcd6cad65accfb510c768ba95545c52b160a37065ccead5`, program `ade-tauri` SHA-256 `e8137cd849cd92cdf30f5221935409c87eb739226c3fee383ac684fe52217a18`, zbudowana z tych samych źródeł przed commitem.

Wynik: spełnione, razem z przypadkiem brzegowym. Na macOS arm64 prawdziwy model zaznaczał słowa w oknie aplikacji. Na Linuksie i Windows stronę i estymację sprawdzono w aplikacji, a prawdziwy model w silniku paczki.

Test: [`read-aloud-voices.e2e.ts`](../../ade/web/e2e/read-aloud-voices.e2e.ts) (dwa testy „word timing”), [`read-aloud-words.test.ts`](../../ade/web/src/read-aloud-words.test.ts), [`read-aloud-sound.test.ts`](../../ade/web/src/read-aloud-sound.test.ts), testy Rust `speech::engine`, `speech::reading`, `speech::speaker` i `speech::voices` w `ade-tauri`.

### Kroki i to, co pokazały

1. Wiersz „Word timing” jest w Ustawieniach → Głos przy głosie lokalnym i chmurowym: licencja CC BY-NC 4.0, 222 MB razem z silnikiem (sam model 205 MB), opis i „Download”. Przy głosach systemowych go nie ma, bo nie dają aplikacji dźwięku i same zgłaszają słowa.
2. Pobranie (macOS). Aplikacja sama pobrała prawdziwy model, pokazała procent i „Installed”. Nieudane pobranie pokazuje powód w wierszu.
3. Zaznaczanie. Kokoro przeczytał „The build passes now. 設定 was read from 25 files, and then привет ends the line.” trzy razy, z tego samego zapamiętanego dźwięku. Chwile zaznaczenia w sekundach od początku każdego z dwóch kawałków:

| Słowo | Bez modułu | Z modułem |
|---|---|---|
| passes | 0,99 | 0,80 |
| now | 1,64 | 1,23 |
| 設定 | 0,02 | 0,02 |
| was | 0,38 | 1,65 |
| read | 0,86 | 1,88 |
| 25 | 2,06 | 2,24 |
| files | 2,43 | 2,90 |
| привет | 4,52 | 4,04 |
| ends | 5,35 | 5,78 |

4. Przypadek brzegowy. 設定, 25 i привет nie mają zapisu łacińskiego, więc model o nie nie jest pytany. Aplikacja szacuje ich czas między znalezionymi sąsiadami i każde z nich zostało zaznaczone po kolei. Gdy moduł nie działa (plik o dobrym rozmiarze, ale pusty), wszystkie słowa dostają estymację, a czytanie idzie dalej. Osobny test w `voice.e2e.ts` pokazuje to samo dla arabskiego i głosu systemowego bez zdarzeń słów.
5. Kliknięcie słowa. Kliknięcie „files” w trakcie czytania przeniosło dźwięk na miejsce znalezione przez model, z różnicą poniżej 0,12 s.
6. Usunięcie wymaga drugiego naciśnięcia, zabiera plik modelu i zostawia głos.
7. Sprawdzenie samego silnika paczki: dwa zdania prawdziwego głosu połączone dwiema sekundami ciszy. Osiem słów wróciło w kolejności, a drugie zdanie zaczęło się po ciszy. Pierwsze słowo drugiego zdania:

| Głos | macOS: koniec ciszy → słowo | Linux: koniec ciszy → słowo |
|---|---|---|
| Piper | 3,23 → 3,32 s | 3,28 → 3,40 s |
| Pocket TTS Small | 3,68 → 3,82 s | 3,68 → 3,82 s |
| Kokoro | 3,90 → 4,28 s | 3,90 → 4,28 s |
| Kitten TTS Mini | 4,89 → 5,46 s | nie sprawdzano |

Test macOS z tej tabeli szedł na wcześniejszej paczce `8a5e8b7de73a2654770097a4749966acd8b1d500d4e6576973e39448eb4c30f9` z tym samym kodem Rust.

### Po niezależnym przeglądzie

Silnik wczytuje teraz osobny program `ade-voice` (macOS), a suma wszystkich jego bibliotek jest wpisana w program. Opis i paczki są w [VOX-10](read-aloud-engines-w2.md#vox-10). Po zmianie na macOS:

- Prawdziwy moduł w oknie aplikacji zaznaczył „files” w 2,90 s, „привет” w 4,04 s i „ends” w 5,78 s, tak jak wcześniej, i znów oszacował 設定, 25 i привет.
- W samym silniku paczki pierwsze słowo po ciszy zaczęło się w 3,32 s (Piper) i 3,82 s (Pocket TTS Small), tak jak w tabeli.
- Uszkodzony silnik zostaje usunięty, wiersz „Word timing” proponuje „Resume”, a czytanie idzie dalej z estymacją.

Na Linuksie po zmianie sprawdzono stronę i estymację, a prawdziwego modelu Word timing nie uruchamiano ponownie.

### Szybkość

- Mac Studio, Metal: znalezienie słów w kilku sekundach dźwięku trwa 0,07–0,11 s, a na samym procesorze 0,8–1,0 s. Pierwsze wczytanie modelu na danym komputerze trwało ponad 10 s, następne około 0,2 s. Pierwsze czytanie po instalacji może więc iść z estymacją.
- Linux arm64 w kontenerze, 4 rdzenie obciążonej maszyny, bez karty graficznej: 11–20 s na około 5 s dźwięku. To wolniej niż mowa, więc na takim komputerze słowa zwykle zostają przy estymacji. `docs/desktop.md` o tym pisze.

### Model i licencja

`mms-forced-aligner-q4_k.gguf` z `yashsingh1/mms-forced-aligner-gguf`, rewizja `27a009eb567352da0f88adc3e4c02184dd8fe9fe`, 205171744 bajty, SHA-256 `fe9fddf7040a98e3ed5d8792663556b1d35d58f82790917ed600367a6ec1e9c3`. Licencja CC BY-NC 4.0, tylko do użytku niekomercyjnego. Mówi o tym wiersz w ustawieniach, dokumentacja i strona licencji. Aplikacja nie zawiera modelu, użytkownik pobiera go sam.

### Wyniki uruchomień

- macOS: `read-aloud-voices.e2e.ts` z prawdziwymi modelami 6/6; `voice`, `voice-destinations` i `voice-settings` 24/24.
- Linux arm64: `dictation`, `read-aloud-voices`, `voice-destinations` i `voice` 33/33.
- Po poprawkach z przeglądu: macOS `read-aloud-voices.e2e.ts` z prawdziwymi modelami 6/6. Linux: oba testy bez prawdziwych modeli dotyczące tej strony przeszły; jedno niepowodzenie testu chmury opisuje [VOX-10](read-aloud-engines-w2.md#vox-10).
- Rust i web: te same uruchomienia co w [VOX-10](read-aloud-engines-w2.md#vox-10), razem z dwoma niezwiązanymi błędami opisanymi tam.
- Wcześniej wykryte i poprawione: kliknięcie słowa w chwili, gdy moduł szukał czasów, czekało na anulowane zapytanie.

### Przebiegi z 2026-12-24

- „the word timing is fetched and deleted in the settings, and one that does not work leaves the estimate”: przeszedł na Windows Server 2025 (przebieg 51465713445, kod 1bd2e805, 15,8 s), na Ubuntu 24.04 x86-64 (przebieg 51427270660, rewizja 0e5d347d, 15,4 s) i na macOS 27.3 na Studio (kod aplikacji 5c428a19, 17,3 s; paczka w [VOX-10](read-aloud-engines-w2.md#przebiegi-z-2026-12-24)). Zaznaczone były wszystkie słowa po kolei, także 設定, 25 i привет.
- „the real word timing marks each word as it is heard, and estimates the ones not in Latin letters”: przeszedł na tej samej paczce na Studio. Moduł pobrany przez aplikację przesunął zaznaczenie „files” z 2,42 s na 2,89 s, „ends” z 5,35 s na 5,77 s, a „was” z 0,36 s na 1,69 s. 設定, 25 i привет dostały czas z estymacji między sąsiadami.
- Na macOS w CI ten pierwszy test nie przeszedł na rewizji 0e5d347d. Przyczynę i poprawkę opisuje VOX-10.
- „VOX-10/11: local system voice selection and non-Latin words without native boundaries” (arabski, głos systemowy bez zdarzeń słów): przeszedł na trzech systemach.
- Windows x86-64, krok „Voices of the packaged app” przebiegu 51427270660: `a_built_app_finds_the_words_of_real_voices` pobrał prawdziwy model i znalazł osiem słów w kolejności. Pierwsze słowo drugiego zdania zaczęło się w 3,32 s przy końcu ciszy w 3,23 s (Piper) i w 3,82 s przy 3,68 s (Pocket TTS Small), tak jak na macOS. Samo szukanie trwało 2,7–3,1 s.

### Co było symulowane

- Systemowe okno wyboru pliku z modelem Kokoro.
- W teście niedziałającego modułu: serwer xAI, który zwracał ton, oraz puste pliki modelu i silnika.
- Dźwięk szedł do cichego wyjścia. Czas słów porównano z ciszą między zdaniami i z estymacją, nie ze słuchem.

### Czego nie sprawdzono

- Prawdziwego dźwięku z chmury. Moduł dostaje go tą samą drogą co dźwięk lokalny.
- Zaznaczania słów prawdziwym modelem w oknie aplikacji na Windows i Linuksie.
- Prawdziwego modelu na Linuksie x86-64 i z kartą graficzną.
