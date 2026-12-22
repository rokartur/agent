# Wynik polecenia w trakcie tury

Wiersze: CHAT-51

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `5461145fde888760de1e8cac55ce7acb66c90e180d5bbf5efc91e5e2c3cc1bc8`, programu `a534b5ddcb4de714cf2b637752aca90d7546d4e2b752e498ccc81d94080d7914`. Podpis aplikacji i archiwum przeszły kontrolę.

Test: W ade/web uruchomiono `bun run e2e --workers=1 e2e/transcript.e2e.ts --grep CHAT-51` w Playwright z ADE_APP wskazującym na program z paczki. Testowy agent ACP przez standardowe wejście i wyjście przekazywał aktualizacje w trzech krokach. Osobne katalogi HOME.

Wynik: Przeszły obie próby. Sprawdzono otwieranie i zwijanie zgrupowanych wywołań, obecność ikony, tekst polecenia i zmianę początkowej informacji na ostatnie 40 z 45 linii. Kod wyjścia 17 pojawił się po zakończeniu polecenia, przed zakończeniem tury. Test odczytał z dziennika przycięte rekordy wywołania i myśli, sprawdził znaczniki oraz limity odpowiednio 65 536 i 262 144 bajtów. Osobna próba potwierdziła etykietę rozmiaru przycięcia po rozwinięciu zakończonej tury.
