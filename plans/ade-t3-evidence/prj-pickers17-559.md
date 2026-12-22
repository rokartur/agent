# Wybór checkoutu, gałęzi i identyfikatora commitu

Wiersze: PRJ-09

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Odniesienie T3 Code 3f4e5a2 oraz ade/src/ui/workspace.rs i ade/src/main.rs. Studio na macOS, McpApp559.app z SHA-256 ade-tauri `481e820c801d29e72f4ecd5c7d95f828c585d1f3ad8e2add47e07110d3a3d23b`.

Test: Playwright na Studio, logi `/tmp/ade-622-47a0/diff17/pj19.log` i pj20.log. Vitest w diff17/unitpj09.log i diff17/unitpjkey2.log, Rust w namingTests559-core.log.

Wynik: 10/10 i 2/2 w oknie, 25/25 komponentów oraz 55/55 testów skrótów i reguł.

1. Niewidoczna lokalnie baza origin/unfetched pozostała dostępna. Plan odmawia utworzenia worktree, zanim Git rozpozna ref. Po wpisaniu dziewięciu znaków SHA pasowała też nazwa gałęzi, ale pierwszy był commit. Enter wybrał go i podgląd zawierał jego skrót. Wybór Local pozostawił sesję w wybranym podkatalogu projektu.
2. Przy szerokości 1920 px różnica lewych krawędzi selektora i kontrolki dodania pliku była mniejsza niż 40 px, jak w teście ADE GPUI. Przy standardowej konfiguracji sprawdzono również kopiowanie gałęzi i odmowę jej zmiany podczas tury.
3. Skróty GPUI kolidują z domyślną konfiguracją T3. Domyślne Mod+Shift+G nadal otwiera wybór bazy zgodnie z CHAT-13, Mod+Shift+B szczegóły wątku zgodnie z WIN-44. Reguły użytkownika z ade::PickWorkspace i ade::PickBranch mogą je przypisać do selektorów. Testy rozstrzygania priorytetów sprawdziły obie postacie keybindings.json, obiekt i listę reguł, z Cmd oraz Ctrl.
4. Po naprawie kolejności ustawiania fokusu w zagnieżdżonym selektorze na VoiceKit559.app przeszło 5/5 scenariuszy w diff17/pj23.log, w tym 4 dotyczące PRJ-09. Po wczytaniu reguł użytkownika Cmd+Shift+G otworzył wybór obszaru, a Cmd+Shift+B listę gałęzi z aktywnym polem filtrowania.
