# Limity importu i wznawianie rozmów

Wiersze: WIN-37, WIN-38

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `c3388c0ca56958b57e5bcfb3bd9cd67b413bad7b909cea197f8d98b97f3e97ad`, programu `66755498414fa1840d928804edc6af147c9a31540050c6712988f49cb2cce163`.

Test: Playwright na spakowanej aplikacji z osobnymi katalogami HOME. W ade/web uruchomiono `bun run e2e --workers=1 e2e/onboarding.e2e.ts --grep WIN-37 --timeout=90000` i analogicznie WIN-38. Wspólna próba importu z ustawień występuje w obu przebiegach. Lokalny adapter testowy rejestruje żądania JSON-RPC bez używania usług dostawców.

Wynik: Przeszły odpowiednio 3 i 2 testy, łącznie 4 różne scenariusze. Dla projektu ze 108 plikami kolejne importy dodały 100, 3 i 0 rozmów. ADE zachował sesję ze 100 000 rekordów, pominął tę ze 100 001, ponad 32 MiB tekstu, pustą, uszkodzoną i plik powyżej 4 GiB. Osobny test na APFS potwierdził, że odrzucony plik o wielkości dokładnie 4 GiB wyczerpuje budżet projektu. Po powiększeniu go o bajt ADE pominął go przed odczytem i zaimportował mniejszy plik.

Po restarcie Codex dostał ten sam identyfikator w thread/resume i turn/start, a Claude Code w session/resume i session/prompt. Adapter nie otrzymał thread/start ani session/new. W historii Codex pozostały dwa prompty w kolejności z pliku, bez wstrzykniętego bloku environment_context.
