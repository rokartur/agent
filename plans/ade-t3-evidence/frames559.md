# Długa rozmowa i porównanie wydajności

Wiersze: CHAT-56
Data: 2026-12-22
Rewizja: Mac Studio ARM64, 6144 × 3456, interfejs 3072 × 1728, 120 Hz według system_profiler. Podpisane kompilacje release ze stanów roboczych. SHA-256 programu Align622.app ad034f71cfe037cd252dfebf94b63057f9452ea03f983eaae8ac9c965c15cc78, VisualRelease559.app 07dd43aeb17c862a575d100d53c0777b9c2fef6b6c2e260493f964ed0c36bbc8.
Test: e2e/thread.e2e.ts z filtrem `CHAT-56|2,000 rows` na VisualRelease559. Dla obu paczek po trzy wywołania `--bench-start`, `ADE_FAKE_CHUNKS=2000 bun bench/run.ts "$exe" streams` oraz `bun bench/run.ts "$exe" terminal`, w kolejności A B B A. Dane na Studio w /tmp/ade-622-47a0/chat559/mixed559b/log, benchBefore559, benchAfter559 i benchRepeat559-{VisualRelease559,Align622} w tym samym katalogu głównym.
Wynik: 2/2 w oknie. Dla ponad 2200 wierszy z nagłówkami, listami, obrazem, myśleniem i planem po przewinięciu 8384 px jednocześnie istniało najwyżej 18 wierszy DOM. Mediana 180 odstępów wyniosła 8,3 ms, p95 9,5 ms, maksimum 10,1 ms. Zwijanie zachowało dwuwierszowy skrót i ukryło trzecią linię. Lista używa TanStack Virtual. W ade/tauri/src/ipc.rs coalesce grupuje aktualizacje w oknie FRAME równym 8 ms.

| Metryka | A przed | B po | B powtórka | A powtórka | Limit |
|---|---:|---:|---:|---:|---:|
| Pierwszy obraz, ms | 1103, 824, 748 | 813, 784, 748 | 746, 753, 706 | 928, 791, 848 | 510 |
| CPU w spoczynku, s/min | 2,70 | 3,42 | 3,12 | 4,31 | 2,4 |
| Osiem strumieni, p95 ms | 10,1 | 10,2 | 10,0 | 10,3 | 10,2 |
| Osiem strumieni, RSS MB | 945,5 | 949,9 | 949,2 | 943,1 | 1000 |
| Terminal, MB/s | 9,68 | 4,72 | 10,03 | 10,01 | cel 10 |
| Terminal, p95 ms | 9,7 | 10,0 | 9,9 | 9,9 | 10,2 |
| Echo klawisza, p95 ms | 6,6 | 6,8 | 5,6 | 1,3 | 11,1 |
| Terminale, RSS MB | 1112,4 | 596,5 | 1131,6 | 1110,6 | 1150 |

Pierwsza próba B nie osiągnęła docelowego obciążenia terminala. Porównanie terminali opiera się na powtórkach. Na współdzielonym Studio trwały również inne prace. Obie wersje przekraczają budżet pierwszego obrazu i CPU w spoczynku. Pomiary nie obejmują zmian wprowadzonych po zbudowaniu VisualRelease559, w tym panelu szczegółów i ochrony wklejanych kluczy. Do odbioru potrzebne są kolejne pomiary na końcowych paczkach przy małym obciążeniu.
