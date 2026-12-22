# Zmienne środowiskowe terminala i usługi

Wiersze: ENV-04

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi, Studio, Linux ARM64 w Dockerze bez sieci.

Test: cargo test --locked --offline --bin agent -- --test-threads=3 environment_selects_the_clipboard_reset_zone_and_effort_colors service::. Dziennik /tmp/ade-622-47a0/cliLinux559/linuxEnvB.log.

Wynik: 25 testów przeszło. Dwa procesy potomne o wyczyszczonym środowisku odczytały PNG przez podstawione wl-paste i xclip. Programy sprawdziły argumenty, a wybór zależał od WAYLAND_DISPLAY. Panel maksymalnego wysiłku z NO_COLOR miał domyślny kolor tekstu i brak tła. TZ=:Europe/Warsaw dało nazwę Europe/Warsaw przy terminie resetu. Dla pustego i brakującego TZ sprawdzono odczyt America/New_York z dowiązania zastępującego /etc/localtime. Test only_absolute_xdg_config_paths_move_the_user_units sprawdził wybór ścieżki konfiguracji systemd.
