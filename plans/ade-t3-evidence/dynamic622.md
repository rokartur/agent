# Argumenty szablonów i nieznane komendy

Wiersze: DYN-04, DYN-08

Data: 2026-12-21

Rewizja: Studio, macOS arm64, ADE Browser640.app z 435d0867, roboczy CLI 0.1.142 po poprawce rozpoznawania nazw w `cli/src/tui/controls/commands.rs`. SHA-256 programu agent 52b6c0fbcd5cabd80f847c9a0034048a8c1943d59b2117792cb348d4958a06a4. Test nie obejmuje CLI 0.1.158 z main.

Test: `bun run e2e e2e/serve-controls.e2e.ts -g 'DYN-04|DYN-08|DYN-10'` z ADE_APP i ADE_AGENT_CLI wskazującymi powyższe programy. Osobny katalog domowy, rzeczywisty agent serve i lokalny symulator modelu.

Wynik: 3/3 w 14,8 s. Log na Studio w `/tmp/ade-622-47a0/dyn2.log`.

- DYN-04. Po wpisaniu `/prompt:orchard "two apples" pears` model dostał „Inspect two apples then pears.”, a rozmowa zachowała pierwotną komendę. Po usunięciu szablonu pojawił się błąd odczytu bez kolejnego żądania modelu.
- DYN-08. Przed poprawką błąd pomijał nazwę komendy. Po poprawce komunikat zawierał „Unknown command /nieznana. /help lists them.”. Prywatny argument pozostał w szkicu, nie trafił do błędu ani do modelu.

Osobno potwierdzono rozróżnienie całego słowa ULTRACODE i ciągu ultracoder. Ta próba nie sprawdzała przełącznika w panelu wysiłku.
