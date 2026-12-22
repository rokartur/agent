# Wybór modelu w ADE i w terminalu

Wiersze: CMD-10

Data: 2026-12-22

Rewizja: agent 31d2733e ze zmianami roboczymi. Porównanie z T3 Code 3f4e5a2, w tym ProviderModelPicker.tsx, ModelPickerSidebar.tsx, ModelListRow.tsx i domyślnymi skrótami modelPicker.*. Studio, macOS, podpisana aplikacja ADE i lokalny agent serve. SHA-256 pliku Rew559.app/Contents/MacOS/ade-tauri wynosi de3eaa2f24d324d5bb03e7ef30edad17d5c32990060c5dd519437d633370d4ea, a cmd10-rust/cli/target/debug/agent 0e906be330b3492cb5c1acc780008fd0e878331b70e8bf2d59545cd753065d42.

Test: Testy Rust tui::tests::panels i tui::tests::window obejmują pominięcie wbudowanych modeli bez dostępnych kont przy zachowaniu modelu lokalnego, wyszukiwanie pełnego identyfikatora bez zmiany modelu, konto work oraz efektywne okna kontekstu 128k i 200k. Testy Vitest obejmują rejestr skrótów TanStack, kontekst otwartego menu, reguły i preferencje. Playwright steruje oknem ADE z osobnym katalogiem domowym, lokalnym serwerem i dwoma fikcyjnymi dostawcami. Sprawdza panel /model, wpisanie i usunięcie filtra, przypinanie przez Tab, zmianę wysiłku, Ctrl+P oraz wyświetlenie kontekstu w terminalu. W menu kompozytora sprawdza Cmd+Shift+M, dostęp do dostawców przez Lewo i Shift+Tab, powrót przez Prawo, przełączanie przez Cmd+Shift+Góra/Dół i wszystkie dziewięć skrótów Cmd+1–9. Dodatkowe przypadki obejmują własne przypisania skrótów, zachowanie szkicu, wąski układ, ulubione, widoczność i trwałość wyboru po ponownym uruchomieniu.

Wynik: Na Studio przeszło 59/59 testów Rust, 73/73 testy Vitest i 7/7 scenariuszy Playwright. Sprawdzenie cargo fmt --check również się powiodło. Logi w /tmp/ade-622-47a0/cmd10-rust/cache3.log, /tmp/ade-622-47a0/cmd10/merged.log i /tmp/ade-622-47a0/cmd10/final.log.

Zakres: Próby bez prawdziwych kont i płatnych zapytań. Konta symuluje test Rust. Dla adaptera ACP bez informacji o dostawcy i bez przestrzeni nazw w identyfikatorze model trafia do wspólnej grupy Models. Nie wykonywano prób na Windows ani Linux.
