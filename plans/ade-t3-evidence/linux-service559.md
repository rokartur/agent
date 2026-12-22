# Uruchamianie usługi przez systemd

Wiersze: CLI-06, OPS-01 (częściowo)

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio, Linux ARM64, Docker bez sieci, UID 1000.

Test: cargo test --locked --offline --test service oraz cargo clippy --locked --offline --all-targets -- -D warnings. Dziennik /tmp/ade-622-47a0/cliLinux559/linuxLifecycleD.log.

Wynik: 4/4 i Clippy bez ostrzeżeń. Plik wykonywalny CLI odmówił restartu przed instalacją. Następnie zapisał jednostkę w niestandardowym katalogu XDG ze spacją w nazwie, włączył serve_tailnet, zlecił włączenie usługi, restart i linger. Sprawdzono cztery oddzielne ostrzeżenia statusu, usunięcie znacznika oczekującego restartu oraz wyłączenie i usunięcie jednostki. systemctl i loginctl były lokalnymi atrapami. Osobny test odróżnił odczyt service.env przy starcie usługi od zwykłego uruchomienia. Wyniki dla macOS i SSH zawiera [raport hostów](hosts559.md). Nadal brakuje próby na Windows i obsługi Harmonogramu zadań.

Powtórzenie z 22 grudnia po dodaniu przypadku bez PATH. Instalacja kończy się wtedy przed zmianą ustawień serve_tailnet. W kontenerze Ubuntu ARM64 z procesem init i ImageMagick przeszło 5/5 testów usługi, 1048 testów binarnych (4 pominięte) oraz Clippy dla wszystkich celów. Dziennik /tmp/ade-622-47a0/cliLinux559/linuxFullG.log. Na macOS ARM64 w serviceSuite559 przeszło 7/7 testów usługi, 1046 testów binarnych (4 pominięte), 129/129 ACP, Clippy i kontrola formatowania.
