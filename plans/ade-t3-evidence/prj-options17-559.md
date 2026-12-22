# Tworzenie projektu i dziedziczenie ustawień

Wiersze: PRJ-02, PRJ-04

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi, odniesienie T3 Code 3f4e5a2. Studio na macOS, QuotaB559.app z SHA-256 ade-tauri `413f3a7b4a6f7800b4f41fb658ad64c20ffc1552c044db88a0782e0a6e9b897e`.

Test: Playwright na Studio, log `/tmp/ade-622-47a0/diff17/pj12.log`, pliki add-project.e2e.ts i projects.e2e.ts. Test Rust multi_repo_defaults_follow_the_settings_layers_and_never_introduce_an_outside_checkout w sweepcheck559-core.log.

Wynik: 6/6 E2E w 28,6 s łącznie z dwiema próbami błędu setupu. Izolowany katalog HOME, prawdziwe lokalne repozytoria Git i atrapa gh. Test nie tworzył zasobów na GitHubie.

1. PRJ-02. Zajęta nazwa została odrzucona przed inicjalizacją Gita. Zajęty katalog pozostał pusty i nie utworzono nazwy z kolejnym numerem. Zweryfikowano powstanie README, ikony, pierwszego commitu i komunikat przy braku tożsamości Git. Publikacja jest domyślnie wyłączona. Po anulowaniu projekt pozostał lokalnie. Po potwierdzeniu wywołanie gh zawierało repo create private-demo --private --source=. --remote=origin --push.
2. PRJ-04. Sprawdzono prefiks, bazę gałęzi, setup, cleanup, hibernację oraz listę domyślnie wybranych repozytoriów projektu. Pola pokazały wartość i źródło z settings.json lub agent.json. Sam fokus i wyjście z sześciu pól nie dodały rekordu projektu. Każda zmiana pojawiła się w indeksie. Wybór api z agent.json ustąpił web z settings.json, następnie projekt wskazał packages/ui. Po skasowaniu nadpisania selektor znów wybrał web. Ustawienie wybiera spośród wykrytych repozytoriów, obsługa dołączania zewnętrznych folderów należy do PRJ-05.
