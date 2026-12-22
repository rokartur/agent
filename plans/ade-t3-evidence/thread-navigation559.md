# Skróty sesji i paleta przełączania

Wiersze: NAV-09, NAV-11, NAV-15
Data: 2026-12-22
Rewizja: Mac Studio, macOS ARM64, JumpNav559.app. SHA-256 programu ec8e6941112dbd32de1b8e675977cc443437c2bca829d2e8fd41c2662ccf47d7.
Test: Playwright na Studio, plik e2e/keys.e2e.ts z filtrem `NAV-15|the command palette runs|T3 Code.s keys run|NAV-09|ctrl-tab goes` oraz e2e/thread.e2e.ts z filtrem `a new session.s agent starts`. Logi w /tmp/ade-622-47a0/chat559/nav15A559/log i /tmp/ade-622-47a0/chat559/nav11model559/log. Testy reguł w src/thread-shortcuts.test.ts i src/sidebar-model.test.ts w zestawie 2680/2680, eventnavcheck559.log.
Wynik: 5/5 oraz 1/1 w oknie. Dla każdej z dziewięciu cyfr test odczytuje identyfikator z widocznego wiersza przed naciśnięciem i porównuje z otwartą rozmową. Sprawdza oba kierunki skrótami z nawiasami i z Tab. W palecie Cmd+1 wykonał polecenie ukrycia paska, a w wyborze modeli wybrał model. W regułach sprawdzono brak domyślnego przejmowania cyfr na WWW i ich jawne przypisanie. Paleta Jump filtrowała po stanie, projekcie i agencie, a przy pojedynczej wartości pomijała grupę filtrów. Działała także po przypisaniu własnego skrótu. Cmd+J otworzył terminal.
Porównanie: T3 Code 3f4e5a2, apps/server/src/keybindings.ts. Domyślne Ctrl+Tab i Ctrl+Shift+Tab należą do thread.next i thread.previous. Z pojedynczą sesją pozostaje nawigacja między kartami ADE.
