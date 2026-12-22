# Aktualizowanie CLI

Wiersze: CLI-08
Data: 2026-12-22
Rewizja: 31d2733e ze zmianami roboczymi, CLI 0.1.142, Studio macOS ARM64.
Test: `cargo test --locked --bin agent` w cli, `agent update`, `agent update now` i start w PTY. Archiwum robocze na Studio w `/tmp/ade-622-47a0/providers559/window.log` i `/tmp/ade-622-47a0/updateCli559/{up559.py,runA.log,latest-ok.out,latest-bad.out}`.
Wynik: 1030 testów zaliczonych, 4 pominięte, w tym zielone testy wyboru kanału, sum, czasu ponowienia i ponawiania restartu usługi. Build źródłowy odmówił podmiany, dodatkowy argument zwrócił instrukcję użycia. Osobno 7/7 prób na kopiach z ustawionym przy kompilacji AGENT_RELEASE i z dwoma adresami GitHuba zastąpionymi w testowej kopii adresami serwera na 127.0.0.1.

Ręcznie zainstalowano stabilną wersję testową dla latest i off, a wersję przedpremierową dla pre-release. Test wykonywał nowy plik z --version. Błędna suma pozostawiła stary plik i usunęła plik tymczasowy. PTY wyświetlił „Updated to v99.0.0. Restart agent to use it.” oraz w próbie z błędną sumą „Update failed”. Kanał off przy starcie nie wykonał żadnego żądania. Serwer wydawał skrypt testowy. Restart usługi sprawdzono przez atrapę systemu usług. Nie zmieniano lokalnej instalacji. Osobne [próby aktualizacji okna](updates-window559.md) obejmują kanał i podpis.
