# Potwierdzanie hooków przy tworzeniu PR

Wiersze: CHAT-42

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, Orchard559.app, SHA-256 `f1d9463e1382403144ada69b3a8be8dfd355f7d0f5451c84722070e9ad27e2bd`.

Test: `bun run e2e e2e/review-actions.e2e.ts -g 'CHAT-42|DIFF-11 DIFF-13'` (3/3 w 12,5 s). Test Rust `pr_push_confirmation_tracks_files_and_config_without_disclosing_command_values` przeszedł w zestawie 1181/1181. Logi na Studio w `/tmp/ade-622-47a0/chat559/orchardPush559/log` i `/tmp/ade-622-47a0/hookRetry559.log`.

Wynik: W lokalnym repozytorium po anulowaniu operacji w oknie PR hook nie wykonał się, a gałąź nie trafiła do zdalnego repozytorium. Zmiana treści hooka lub konfiguracji unieważniła poprzednie potwierdzenie. Komunikat podaje pliki i klucze konfiguracji bez wartości poleceń.

Zakres: Próba obejmuje tworzenie PR w interfejsie. Pozostaje obsługa narzędzia dostawcy bez możliwości wyświetlenia pytania o hooki.
