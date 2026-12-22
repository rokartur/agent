# Łączenie komputerów z pliku i przez okno

Wiersze: HOST-09

Data: 2026-12-22

Rewizja: Studio, podpisany Traits559.app, SHA-256 ade-tauri daea453446c49b6cda5542510d3215b47fb693e69177834ffea044a88acbe4c3. Dodatkowo test poprawki interwału TanStack Query.

Test: Playwright CEF na dwóch osobnych profilach, e2e/linked-hosts.e2e.ts 4/4 (host559/temp/link2.log), osobna próba importu 1/1 (link1.log). traitsTests559.log 1173/1173, m.in. an_answer_links_with_the_pull_request_sharing_and_the_link_back_the_owner_picked, a_link_unused_for_thirty_days_ends_on_both_computers, links_do_not_chain, link_several_reports_each_line_and_leaves_a_computer_already_linked_as_it_is i a_policy_that_does_not_say_true_keeps_them_off_and_nobody_turns_them_on. Vitest linked-hosts-model.test.ts 25/25, client-access-views.test.tsx 35/35 (host559/temp/polling.log).

Wynik: W oknie oba profile musiały zezwolić na połączenia. Uprawnienie tylko do odczytu nie pozwalało uruchomić sesji. Odwołanie zgody po stronie celu i usunięcie powiązania u źródła działają. `ade-tauri environment link --from FILE|-` działa w lokalnym profilu właściciela na Uniksie. Wyłączona funkcja, SSH, brak rekordów i zbyt duże dane kończą się odmową. Plik z komentarzem i pustą linią dał wynik „linked” dla wiersza 3. Powtórzenie przez stdin zachowało powiązanie („kept”). Dodanie błędnego wiersza dało osobny wynik „failed” i niezerowy kod wyjścia, bez ujawniania kodów i adresów w stdout/stderr. Test Rust potwierdził powiązanie zwrotne, brak łańcuchów i wygasanie po 30 dniach. Polityka wyłączająca funkcję blokuje również timer widoku mimo oczekującej wcześniej propozycji. W Windows import wielu adresów pozostaje dostępny z okna.
