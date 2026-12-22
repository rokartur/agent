# Grupowanie projektów między środowiskami

Wiersze: BAR-11

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. RepoMenu559.app, SHA-256 pliku wykonywalnego d6d59c2e68edc252d04ce702095d9e467cef0ee2d8f60002aa4ca3e6fb96537f.

Test: `bun run e2e e2e/sidebar-groups.e2e.ts -g 'BAR-11|BAR-50|BAR-58: group'`, Vitest repoHintWeb559, Rust repoHintTests559 oraz repoSuite559. W teście okna zapisano metadane odłączonego hosta. Osobno sprawdzono ich tworzenie w CLI i rozpoznawanie lokalnego repozytorium w Tauri.

Wynik: 3/3 E2E, 2748/2748 Vitest, 1202/1202 wybranych testów Tauri, 1044 testy CLI i 129 ACP. Wyjątek dla repozytorium połączył dwa katalogi src mimo globalnego trybu osobnego. Katalog docs pozostał oddzielny. Zwinięcie i ponowne rozwinięcie grupy objęło odpowiednie wątki. Test modelu sprawdza odwrotny wyjątek i zachowanie ścieżki fizycznej przy wyświetlaniu w innej grupie. Do rozpoznania zdalnego katalogu aplikacja nie używa lokalnego systemu plików.

Zakres: hosty bez metadanych Git zachowują dotychczasowe grupowanie. Test nie ustanawiał połączenia z drugim urządzeniem przez Tailscale.
