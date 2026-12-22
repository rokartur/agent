# Wygląd i aktywność terminala Agent CLI

Wiersze: SET-20, SET-21, SET-39, SET-40, SET-41, SET-43, SET-44, SET-45, SET-46
Data: 2026-12-22
Rewizja: ADE 0.1.138, Agent 0.1.142, Studio macOS ARM64. SHA-256 pliku wykonywalnego DisplayApp559.app `09be827ebcf5b1f058762c6d4205c77dc5cb232c62177f3bea4767111e364a2d`, CLI displaycli559 `7b20cf4ad16f116e13c483892df3746f433b65b33a837871504eee5f5fc6f9d6`.
Test: W ade/web uruchomiono `bunx playwright test e2e/serve-terminal-preferences.e2e.ts e2e/agent-defaults.e2e.ts -g 'SET-20|SET-39'`. Ustawienia ogólne przy zakresie projektu są zablokowane. Próba zapisu przechodzi na urządzenie. W części dotyczącej wyglądu zmieniono pięć opcji i dwa przełączniki terminala. Zmiany CLI odczytano z pliku i ponownie otwarto podstronę. Zdarzenia terminalowe pochodziły z aktywnego procesu CLI z lokalnym serwerem HTTP zamiast płatnego API.
Wynik: 3/3 E2E po poprawieniu zakresu ustawień w teście, 98/98 Vitest, 289/289 wybranych prób Tauri i 1023 zaliczone testy CLI (4 pominięte). Dzienniki Studio pod `/tmp/ade-622-47a0/` to `win559/display-full2.log`, `win559/display-vitest.log`, `displaycheck559.log` i `displaycli559/window.log`.

- SET-20, SET-21. `terminal_corner_obeys_the_cost_and_account_preferences_independently` używa modelu z kontem work i opłaty 1,25 USD. Zmiany obu ustawień niezależnie ukrywają każdy element w rzeczywistym widoku narożnika CLI. Testy agent::usage obejmują cenę katalogową i pierwszeństwo naliczonej opłaty.
- SET-39, SET-40. Zarejestrowano sygnały OSC 777 oraz OSC 9;4 w kliencie tuni. W tle dotarły powiadomienia z treścią PushNotification, prośbą o zatwierdzenie zapisu i odpowiedzią po zakończeniu. Przy aktywnym terminalu powiadomień nie było. Odczytano stan zajętości 3 i powrót do 0. Przy wyłączonych ustawieniach brak powiadomień i sygnału zajętości. Test kończy się rzeczywistym zapisem pliku w katalogu próbnym. To próba protokołu, bez badania systemowego centrum powiadomień.
- SET-41. `terminal_slash_menu_scrolls_at_the_selected_row_limit_and_counts_remaining_commands` potwierdza domyślne sześć wierszy, ograniczenie do czterech, przewijanie, zmianę licznika i pozycję końcową. E2E zapisuje liczbę 8.
- SET-43. `every_working_animation_but_the_star_moves_at_a_steady_width` i `done_rows_follow_the_working_animation_setting` obejmują symbole pracy i ukończenia tury. Okno zapisuje diamond zamiast domyślnego flower.
- SET-44, SET-45. Próby tui::palette obejmują dobór według tła, NO_COLOR, ANSI i zmianę kolorów w paletach daltonized. Próby tui::diff obejmują zgodność nazw z two_face, zachowanie kolorów nazwanych motywów i możliwość zmiany kolorów auto. Okno zapisuje dark-daltonized i Dracula.
- SET-46. `group_tools_turn_folds_everything_before_the_answer` porównuje zawartość wierszy obu trybów przy dwóch wywołaniach rozdzielonych odpowiedzią. `expanded_tool_call_puts_the_output_under_a_hook` sprawdza widok rozwinięty. Okno zapisuje zmianę run na turn.

Ustawienia dotyczą terminala i nowych sesji CLI. Nie nadpisują niezależnych motywów ani grupowania kart w oknie ADE.
