# Pierwsza wiadomość i awaria skryptu setup

Wiersze: PRJ-18

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi, odniesienie T3 Code 3f4e5a2. Studio na macOS, Recover559.app z SHA-256 ade-tauri `3e3b6f742fecfc02ad8663ab98bf33e5dd7274e7cef202ecfb5031401f9b6205`.

Test: Playwright na Studio, logi `/tmp/ade-622-47a0/diff17/pj17.log` i pj12.log. Próby przed poprawką w pj10.log. Testy korzystają z lokalnego Gita, skryptów POSIX i kontrolowanego procesu testowego zamiast zdalnego dostawcy.

Wynik: 2/2 w workspaces.e2e.ts w 9,8 s oraz pomyślny restart w sidebar.e2e.ts.

1. Po zatwierdzeniu skrypt utworzył plik sygnalizujący oczekiwanie. Naciśnięcie Enter w tej fazie nie uruchomiło drugiego procesu i nie przyniosło odpowiedzi. Po zwolnieniu blokady setup zapisał znacznik, agent uruchomił się w nowym worktree i odpowiedział na oczekującą wiadomość bez drugiego Enter.
2. Przy kodzie wyjścia 17 okno pokazało błąd, proces agenta uruchomił się po zakończeniu skryptu i nie otrzymał wiadomości. Wywołanie send_prompt zostało odrzucone, pole nadal zawierało szkic. Dopiero Continue without setup oraz Enter przekazały wiadomość, bez ponownego startu agenta. Osobny test po restarcie sprawdził oba strumienie, kod wyjścia i niewysłany tekst. Wcześniej log setupu trafiał do historii i blokował start procesu przy błędzie.
