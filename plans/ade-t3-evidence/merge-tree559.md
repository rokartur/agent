# Scalanie bez zmiany katalogu roboczego

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. Ubuntu 24.04 i macOS, ARM64.

Test: cargo test --locked -p ade-core --lib -- --test-threads=3. Na Linuksie także cargo clippy --locked -p ade-core --lib -- -D warnings w trybie offline.

Wynik: Git 2.43 na Ubuntu zwrócił sukces z merge-tree mimo usunięcia obiektu drzewa jednej z gałęzi (linuxCore559/coreD.log). Przed scaleniem ADE sprawdza teraz oba drzewa dla konkretnych identyfikatorów commitów. Dla rozbieżnych historii i dla fast-forward testy usuwają drzewo w tymczasowym repozytorium i potwierdzają odmowę bez przesunięcia main. Po zmianie na Linuksie przeszły 463 testy, pominięto 5, Clippy przeszedł (linuxCore559/coreF.log). Na macOS przeszło 475 testów, pominięto 6 (devCheck559-merged.log). Dzienniki są na Studio w /tmp/ade-622-47a0.
