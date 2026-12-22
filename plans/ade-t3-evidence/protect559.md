# Ochrona jednostek systemd przed brakiem pamięci

Wiersze: OPS-02

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi, Studio, Linux ARM64 w Dockerze bez sieci.

Test: cargo test --locked --offline --bin agent -- --test-threads=3 environment_selects_the_clipboard_reset_zone_and_effort_colors service::. Dziennik /tmp/ade-622-47a0/cliLinux559/linuxEnvB.log.

Wynik: 25 testów przeszło, w tym 7 dla protect. W prywatnym drzewie plików wykonano skrypt z atrapami systemctl i sudo. Testy objęły podgląd przed zapisem, odmowę, --yes, wybór załadowanych usług SSH i Tailscale, aktualizację oom_score_adj, przywrócenie drzewa przez --undo oraz pozostawienie wspólnych ustawień drugiego użytkownika. Dodany test a_conflicting_file_stops_the_whole_plan_before_apply_or_undo sprawdził zerwane dowiązanie oraz ręcznie zmieniony plik o nazwie generowanej przez program. Zarówno ponowne zastosowanie, jak i cofnięcie ustawień przy konflikcie pozostawiły drzewo bez zmian. Nie modyfikowano prawdziwego systemd ani nie wywoływano presji pamięci na Studio.
