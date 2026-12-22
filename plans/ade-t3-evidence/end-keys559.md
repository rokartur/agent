# Zakończenie bieżącej sesji z kompozytora

Wiersze: KEY-18, KEY-19
Data: 2026-12-21
Rewizja: 31d2733e ze zmianami roboczymi na Studio. Scroll559.app SHA-256 `c492966d86dfdc252cce76e433cad1971351a9ac85d392805a10ba63548929cc`, CLI SHA-256 `4b924d0f8e287963813f3c0e98f553796f18892c19343cab543dabb401a8fd0f`.
Test: na Studio `bun run e2e e2e/serve-end-session.e2e.ts --workers=1 --timeout=80000` z podpisaną aplikacją, rzeczywistym Agent CLI, tymczasowym HOME i lokalnym serwerem HTTP udającym dostawcę. Vitest dla composer-views, keys, keys-rules, typecheck oraz oxlint.
Wynik: 3/3 E2E w 20,5 s i 87/87 Vitest. Typecheck i oxlint bez błędów. Log Studio `/tmp/ade-622-47a0/cmd559/run-bOz8/run.log`.

Ctrl+C zachowuje zaznaczony tekst i czyści niezaznaczony szkic. W pustym polu pierwsze naciśnięcie wyświetla podpowiedź na 1,5 s. Próba potwierdza jej wygaśnięcie i zakończenie sesji po dwóch kolejnych naciśnięciach. Ctrl+D pozostawia szkic bez zmian i kończy sesję przy pustym polu. W obu przypadkach znika gniazdo procesu, aplikacja pozostaje otwarta, nadal widać odpowiedź i przycisk wznowienia. Skróty nie generują zapytań do modelu.

Próby osobno potwierdzają odmowę przy dodatkowym terminalu i obserwatorze zdarzeń. CLI sprawdza generację procesu, klienta, PID i ID sesji. Dodatkowa próba na starszej binarce CLI bez tej operacji (SHA-256 `2c04b590b11d6680fd9a99bef45269a5c2c159987a97b6a22d69004ebce1baf1`, log Studio `/tmp/ade-622-47a0/cmd559/run-TGuh/run.log`) potwierdziła odmowę z podpowiedzią /detach, dalszą dostępność procesu i aktywny edytor. Zdalny host jest wykluczony przed połączeniem z lokalnym gniazdem. W tych próbach nie uruchamiano zdalnego hosta.
