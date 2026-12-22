# Podgląd rozmowy na pasku i w tytule

Wiersze: BAR-63

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `8d2b54ad9d1451218526c31398a3396542d5489042b7268febc52802a9dd87d0`, programu `cc1a85880c7429f72a164c874127d1819c197cc21c8232a7a8cabec053a8f51f`.

Test: Playwright na spakowanej aplikacji z osobnymi katalogami HOME. W ade/web uruchomiono `bun run e2e --workers=1 e2e/navigation.e2e.ts e2e/window.e2e.ts --grep BAR-63 --timeout=65000` z ADE_APP wskazującym na program z paczki. Test korzysta z lokalnego repozytorium i worktree Git. Zamiast sieciowego gh podstawiono skrypt, który zapisuje wywołania, zwraca różne wyniki, kończy się błędem lub czeka 45 sekund.

Wynik: [Wiersz i nagłówek](../../ade/web/e2e/navigation.e2e.ts) przeszły w bar666k-tabs.log. [Karta czatu i druga rozmowa](../../ade/web/e2e/window.e2e.ts) przeszły po dodaniu brakującego importu seedSession w starszej kopii testu na Studio (bar666k-window.log). Sprawdzono podpis aplikacji i archiwum ZIP. Przeszły Clippy dla ade-tauri ze wszystkimi celami, test uprawnień, typecheck, lint, fmt i 2628 testów frontendu, 2 pominięto (bar666k-clippy.log, bar666k-rust.log, bar666k-final-*.log w /tmp/ade-663-ui). Lokalnie z nowszymi panelami przeszło 2637 testów, 2 pominięto.

- W poprzedniej paczce karta ujawniała niewysłany szkic zamiast ostatniej odpowiedzi (bar666k-before.log). Po poprawce oba miejsca pokazały ostatnią odpowiedź złożoną z dwóch fragmentów, bez szkicu i starej odpowiedzi. W układzie z dwoma panelami każdy tytuł wyświetlił odpowiedź swojej rozmowy.
- Do pierwszego najechania nie wywołano gh. Wiersz i nagłówek współdzieliły jedno wywołanie dla topic. Karta pokazała projekt, gałąź, PR nr 7 i po jednym sprawdzeniu zakończonym sukcesem, błędem i w toku. Po zmianie gałęzi w otwartej karcie pojawił się PR nr 19. Po kolejnym przełączeniu i błędzie gh zniknął stary PR, pozostała treść.
- Podczas ostatniego wywołania widać było lokalną gałąź i odpowiedź. Udało się przejść do innej rozmowy, gdy proces wciąż działał. Próba wykryła zakończenie procesu po limicie 15 sekund. Dziennik zawierał po jednym wywołaniu na każdą z czterech gałęzi.
