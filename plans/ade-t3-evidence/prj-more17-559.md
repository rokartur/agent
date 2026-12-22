# Dodanie kolejnego repozytorium do otwartej rozmowy

Wiersze: PRJ-06

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi, odniesienie T3 Code 3f4e5a2. Studio na macOS, Sweep559.app z SHA-256 ade-tauri `b4132670e6a9c10daa260a6c597c1478682c75c443069a89416df9bc817d3924`.

Test: Playwright na Studio, log `/tmp/ade-622-47a0/diff17/pj18.log`, workspaces.e2e.ts. Próby przed poprawką w pj13.log i pj14.log. Testy Rust w sweepcheck559-core.log obejmują a_folder_that_is_a_repository_is_its_own_only_entry_and_many_repositories_start_unselected, discovery_finds_repositories_one_level_down_and_one_deeper_in_plain_folders i a_repository_that_is_not_in_the_project_or_has_no_commits_is_refused_before_anything_exists.

Wynik: Scenariusz okna przeszedł w 7,9 s. W projekcie wielorepozytoryjnym pierwszy checkout zawierał wyłącznie web i api. Okno Other repositories udostępniło other. Po dodaniu sprawdzono właściwy plik z main i .git, ten sam identyfikator rozmowy i brak ponownej oferty dodania. Próby dołączenia spoza projektu oraz ponownego dołączenia repozytorium zostały odrzucone. Setup dodanego repozytorium nie wykonał się. Skrypt nie jest uruchamiany automatycznie, nie są też kopiowane lokalne pliki.

1. W ade/core/src/workspace/plan.rs próg AUTO_SELECT wynosi 8. Bez nadpisania projektu domyślnie zaznaczane są repozytoria z commitami przy liczbie wykrytych do ośmiu włącznie, powyżej nie jest zaznaczone żadne.
2. Przed poprawką pusty wątek z samym logiem przygotowania nie miał kontrolek ani w kompozytorze, ani w szczegółach wątku. Test otwiera teraz rzeczywisty panel szczegółów i korzysta z widocznej kontrolki.
