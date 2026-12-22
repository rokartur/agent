# Pi przez lokalny protokół RPC

Wiersze: AGT-17, AGT-18

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA-256 ade-tauri w Fast559.app `5aad625ca688d7af187d6513672edba37546fd5050e3c4c2ce9ddc24e611eab2`.

Test: `bun run e2e e2e/pi-rpc.e2e.ts --workers=1 --timeout=42000` na Studio, test Rust `providers::pi::tests::pi_owns_session_and_permission_flags`, TypeScript i oxlint.

Wynik: 3/3 E2E w 12,8 s. Pi na podstawie kontrolowanych odpowiedzi RPC 0.84.3 udostępnia listę modeli albo Pi default, wymaga --model przy --provider, przekazuje --no-approve, rozróżnia max oraz Fast przez service_tier lub speed. Przy pytaniach select, confirm, input, editor sprawdzono wymianę odpowiedzi przez kompozytorowy protokół IPC. Rozszerzenie załadowano z aplikacji i potwierdzono odmowę wykonania polecenia. W dzienniku pojawiły się powiadomienie i wynik podagenta. Ponowne otwarcie aplikacji wznowiło zapisaną sesję. Fork i cofnięcie do pierwszej tury zachowały tylko pierwszą parę wiadomości. Wysłanie kolejnej wiadomości do sesji macierzystej po utworzeniu kopii potwierdziło niezależne historie.

Test użył tymczasowego katalogu domowego i atrapy Pi. Nie logował się do dostawcy ani nie pobierał opłat. Wskazówki dotyczące /trust sprawdzono w kodzie. Test odpowiadał przez IPC, bez klikania formularzy.
