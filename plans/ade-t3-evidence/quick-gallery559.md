# Ostatnie sesje, szybkie otwieranie i galeria

Wiersze: NAV-10, NAV-16, NAV-20
Data: 2026-12-22
Rewizja: Mac Studio, macOS ARM64, podpisana SwipeGallery559.app z ADE_GALLERY=1 (SHA-256 eb6ee6166e5cf774155240746b8b2319d15254a73403286d2316bb81e433aad7). Standardowa EventNav559.app bez galerii (6c5555369c0552a0796d115ee8ed12ae14a729b6a82473b452d17ae804ec80f3).
Test: w ade/web uruchomiono Playwright dla e2e/keys.e2e.ts i e2e/app.e2e.ts oraz bun run e2e:gallery. Logi na Studio pod /tmp/ade-622-47a0 w chat559/navEventC559/log, chat559/quickA559/log, chat559/galleryprod559/log, gallerynav559/log i quickcheck559.log.
Wynik: w navEventC559 przeszły oba testy skrótów. Po przypisaniu poleceń thread.recent.next i thread.recent.previous do Ctrl+Tab i Ctrl+Shift+Tab przytrzymanie pokazało listę, Escape anulował wybór, a zwolnienie Ctrl zatwierdziło. Po archiwizacji B przez menu kontekstowe zostały tylko A i C. We wcześniejszym quickA559 próba archiwizacji przez zaznaczenie wielu sesji nie potwierdziła usunięcia dokładnie jednego wiersza. W tej samej serii quick open przeszedł, Escape przywrócił fokus wiersza, a wpisanie sr/dpt otworzyło src/deep.txt. Testy jednostkowe obejmują też Unicode i separatory ścieżek. TypeScript, oxlint i 2681/2681 Vitest przeszły.
Porównanie: 2/2 w galerii, 418 demonstracji w każdym z dwóch motywów bez błędu montowania. Sprawdzono nazwy ikon z prywatnego podmodułu Iconly i liczbę znaków marek. W standardowej paczce 1/1, bezpośrednia trasa /components zwróciła Not Found. To kontrola zawartości i montowania, nie porównanie obrazów piksel po pikselu.
