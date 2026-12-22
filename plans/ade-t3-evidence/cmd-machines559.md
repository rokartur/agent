# Zmiana komputera i przenoszenie sesji

Wiersze: CMD-56, CMD-57
Data: 2026-12-22
Rewizja: ADE 0.1.138, Agent 0.1.142, Studio macOS ARM64. SHA-256 pliku wykonywalnego GuideApp559.app `512973e8ad080095b3ccad7681baa092a7b69be26a970549b5bae5a6bef72e9d`, CLI displaycli559 `7b20cf4ad16f116e13c483892df3746f433b65b33a837871504eee5f5fc6f9d6`.
Test: W ade/web uruchomiono `bunx playwright test e2e/environment-handoff.e2e.ts e2e/environments.e2e.ts e2e/serve-picker.e2e.ts -g 'CMD-5[67]|X-0[1-5]|PKEY-17|the list is two local files|host shortcut shows'` i sprawdzono testy CLI move_thread, tailnet i tui::tests::window.
Wynik: 11/11 E2E i 1023 zaliczone testy CLI (4 pominięte). Testy okna obejmują puste i lokalne cele przenosin, brak zapisu, odmowę połączenia, nieznany komputer, listę środowisk, odłączanie tylko żądającego terminala, odtworzenie po przerwanym przekazaniu i ochronę przed powtórnym transferem.

Test `a_moved_thread_arrives_with_the_same_head_and_status` przeniósł sesję pomiędzy dwoma repozytoriami na Studio i sprawdził gałąź, HEAD, pliki nieśledzone oraz osobne zmiany w indeksie i poza nim. `attached_terminals_share_the_smallest_frame_but_requests_follow_the_typist` potwierdził przekazanie tego samego celu obu terminalom. `environment_and_attach_release_only_the_terminal_asking_to_switch` sprawdził drugą ścieżkę. Użyto lokalnych odbiorców i gniazd testowych bez przenoszenia danych na fizyczny drugi komputer.
