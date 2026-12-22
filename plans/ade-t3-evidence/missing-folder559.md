# Odzyskiwanie rozmowy po utracie katalogu

Wiersze: BAR-54, PRJ-21

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Studio macOS ARM64, Orchard559.app, SHA-256 ade-tauri `f1d9463e1382403144ada69b3a8be8dfd355f7d0f5451c84722070e9ad27e2bd`. Usage559.app SHA-256 ade-tauri `dd93baa96d426c4125ec0484ea34c07e5d1a6b3ccbfc6fbe60314516a71c7924`. T3 Code 3f4e5a2 docs/user/thread-sidebar.md, ADE a_missing_folder_gets_a_banner_and_a_chosen_folder_takes_its_place.

Test: Playwright ade/web/e2e/workspaces.e2e.ts -g BAR-54, 4/4 w 8,9 s. Logi Studio /tmp/ade-622-47a0/diff17/pj68.log, pj68.sha, tcBar54.log. W pressureTests559.log przeszły także missing_project_recovery_validates_every_thread_before_changing_any i only_a_missing_folder_can_be_replaced_and_the_session_survives. Próba przeniesienia przy aktywnej drugiej sesji pozostawiła obie przy poprzedniej lokalizacji. Po zatrzymaniu i ponownym otwarciu magazynu odczytano nową lokalizację obu wątków. Powtórka na Usage559.app 4/4 w zestawie 12/12 (diff17/pj70.log). Katalog wskazywała testowa odpowiedź systemowego selektora, a na wiadomość odpowiadał lokalny agent testowy.

Wynik: Baner znajduje się za transkrypcją. Check again zgłosiło niedostępność folderu, a po jego odtworzeniu wznowiło rozmowę. Change project folder przełączyło oba wątki korzystające ze starego katalogu i pozostawiło osobny checkout w jego katalogu. Choose folder podmieniło tylko katalog wybranego wątku. Continue without project utworzyło nowy katalog pod .agents/app/scratch dla pojedynczej rozmowy. We wszystkich wariantach okno zachowało wcześniejszą wiadomość oraz niewysłany szkic. Wysłanie szkicu w tym samym wątku dało odpowiedź.

Zakres: Wątki prywatne, przeniesione, pracujące i sesje zarządzane przez aktywny serwer CLI z własną historią wymagają przywrócenia źródłowego folderu lub zakończenia pracy. Ustawienia i zgody powiązane z wcześniejszą ścieżką nie są automatycznie nadawane nowej.
