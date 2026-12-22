# Limity z osobnych źródeł HTTP

Wiersze: USE-09

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, macOS ARM64, QuotaB559.app, SHA-256 `413f3a7b4a6f7800b4f41fb658ad64c20ffc1552c044db88a0782e0a6e9b897e`.

Test: `bun run e2e e2e/usage.e2e.ts -g USE-09`, logi na Studio w `/tmp/ade-622-47a0/chat559/quotaC559/log`. Próby Rust w `usage::quota::tests` w `opscheck559.log`.

Wynik: 1/1 w oknie i 2/2 w Rust. Dwa lokalne źródła, z których jedno zwraca przekierowanie, a drugie wymaga tokenu, potwierdziły niezależne wyniki. Aplikacja nie poszła za przekierowaniem. Pole providerInstanceId powiązało okno z kontem work-codex w szczegółach wątku. W Usage → Limits widoczne były także dane o błędzie drugiego źródła. Odpowiedź IPC z listą źródeł i plik z ustawieniami nie zawierały tokenu testowego.

Adres poza pętlą zwrotną wymaga HTTPS. Adresy z loginem, parametrami zapytania lub fragmentem są odrzucane. Bearer jest przechowywany tylko w pamięci procesu, po ponownym uruchomieniu trzeba go wpisać ponownie. Nie wywoływano zewnętrznych usług.
