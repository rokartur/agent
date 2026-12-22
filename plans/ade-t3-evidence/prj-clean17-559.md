# Usuwanie wybranych worktree i raport sprzątania

Wiersze: PRJ-20

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi, odniesienie T3 Code 3f4e5a2. Studio na macOS, McpApp559.app z SHA-256 ade-tauri `481e820c801d29e72f4ecd5c7d95f828c585d1f3ad8e2add47e07110d3a3d23b`.

Test: Playwright na Studio, log `/tmp/ade-622-47a0/diff17/pj19.log`, worktrees.e2e.ts. Testy Rust w sweepguard559-core.log oraz sweepguard559.log, w tym workspace::recover i sweep_clean.

Wynik: 10/10 E2E w 1,4 min, 302 zaliczone testy rdzenia, pięć pominiętych, 800/800 Tauri.

1. W projektach wybrano Worktrees and script approvals oraz Delete now. Wysłanie samego apply bez potwierdzenia zakończyło się odmową. Z ośmiu dodatkowych checkoutów trzy początkowo kwalifikowały się do sprzątania, żaden nie był zaznaczony. Anulowanie zachowało katalog. W drugiej próbie zaznaczono dwa i w jednym zapisano plik po podglądzie. Raport potwierdził 1 usunięty, 6 zachowanych, 0 błędów i 1 osierocony. Sprawdzono rzeczywiste pliki, wpisy .git i zachowanie wszystkich poza jednym czystym wybranym checkoutem, w tym obcego, aktywnego i współdzielonego.
2. Próby Rust objęły klasyfikację, bezpieczną adopcję niedokończonego checkoutu, odmowę dla obcego katalogu i zmianę HEAD. Skrypt cleanup, który po weryfikacji utworzył plik, zatrzymał usuwanie i plik pozostał na dysku. Po czystym usunięciu zniknęła również informacja o własności gałęzi. Test BAR-17 potwierdził blokadę startu sesji w trakcie skryptu.
3. Osobno sprawdzono usuwanie pojedynczego checkoutu dopiero po potwierdzeniu listy zmian oraz worktree_prune po zniknięciu katalogu. Zbiorcze sprzątanie ma ostrzejsze warunki i nigdy nie używa wymuszenia. Reguły automatyczne i dziedziczenie należą do PRJ-19.
