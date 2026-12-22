# Szybki checkout na APFS

Wiersze: PRJ-12

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Odniesienie T3 Code 3f4e5a2, CheckoutCloner.ts oraz worktreeCheckoutCache.ts. Studio macOS, Git 2.56.1, Fast559.app SHA-256 ade-tauri `5aad625ca688d7af187d6513672edba37546fd5050e3c4c2ce9ddc24e611eab2`.

Test: Playwright ade/web/e2e/worktrees.e2e.ts PRJ-12, 1/1 w /tmp/ade-622-47a0/diff17/pj36.log. Rust fastTests559-core.log 328 zaliczonych, 6 pominiętych, 129 poza filtrem. fastTests559.log 939 zaliczonych, 538 poza filtrem.

Wynik: Włączono opcję Labs na czystym profilu. Z sześciu utworzonych checkoutów trzy użyły clonefile na APFS, w tym ponowne użycie tego samego commitu i checkout kolejnego commitu. Przy sparse checkout, pliku z atrybutem filter=lfs oraz po wyłączeniu opcji użyto zwykłego Git. Test LFS użył lokalnego filtra cat bez pobierania danych. Weryfikowano emitowane kroki, stan git status i zawartość plików. Zmiany w głównym katalogu i pierwszym worktree nie trafiły do następnych checkoutów. Wyłączenie opcji usunęło cache, zachowując istniejące worktree i lokalne zmiany.

Rust potwierdził jednokrotne wywołanie hooka post-checkout na gałąź oraz odrzucenie wersji 2.41.1 i rozpoznanie 2.42.0 z sufiksem Apple. Przy różnym identyfikatorze woluminu ścieżka rezygnuje z klonowania przed rejestracją worktree. Na Studio nie użyto dodatkowego woluminu ani rzeczywistej instalacji starszego Git. Test potwierdza użycie mechanizmu copy-on-write, bez pomiaru czasu przyspieszenia.

Implementacja przechowuje jeden ostatni commit na repozytorium i sprawdza jego zawartość względem osobnego indeksu przed utworzeniem checkoutu. Fast559.app poprzedza dodatkową kontrolę starych zadań po wyłączeniu opcji.

Po dodaniu kontroli kolejki i selektywnego usuwania potwierdzono w imagesTests559-core.log 329 zaliczonych, 6 pominiętych i 129 poza filtrem. Test stale_jobs_and_edited_seeds_cannot_repopulate_or_contaminate_a_checkout odrzucił zmianę śledzonego pliku i dodatkowy plik we wzorcu checkoutu, zachował osobny plik poza nim i odmówił użycia zapisanego wcześniej ustawienia po jego wyłączeniu. W imagesTests559.log przeszło 947 testów, 533 poza filtrem.

Ponowny test po zabezpieczeniach na podpisanej Images559.app z SHA-256 ade-tauri `0f0205c206a12dca2eafb5cfa98bc351de1dadb603010bf18eab3d71d0b8e6a9` zakończył się wynikiem 10/10 w 57,2 s. Log /tmp/ade-622-47a0/diff17/pj37.log obejmuje worktrees.e2e.ts, workspaces.e2e.ts i serve-worktrees.e2e.ts. Dwa testy PRJ-12 potwierdziły obsługę przełącznika, przywrócenie zwykłego Git po modyfikacji plików wzorca i ochronę obcego pliku podczas sprzątania. Pozostałe osiem scenariuszy objęło pierwszy prompt, polecenia układu worktree oraz reguły i przegląd usuwania. W imageWeb559.log przeszły 2734 testy interfejsu.
