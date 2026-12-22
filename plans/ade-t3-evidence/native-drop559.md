# Upuszczenie katalogu z systemu w oknie Agenta

Wiersze: BAR-13, CHAT-32

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi, macOS ARM64 na Studio. SHA-256 programu ade-tauri przed zmianą b9df7a59609ab848f629867cbbbb50331fd2c96f65d4cb6a11798904230cfdf7 (ReqWatch559.app), po zmianie e73f19f4355c44a189db18af4f6a5a43115024ce425ed822f998fa560445c2dc (DropFix559.app).

Test: w ade/web skompilować swiftc e2e/sidebar-drop.swift -o "$TMPDIR/ade-native-drop" i ustawić ADE_TEST_NATIVE_DROP na bezwzględną ścieżkę do wyniku. Z ADE_APP wskazującym program z paczki uruchomić bun run e2e e2e/sidebar-drop.e2e.ts e2e/thread.e2e.ts -g 'BAR-13|CHAT-32'. Osobny proces AppKit rozpoczyna przeciągnięcie plików przez NSDraggingSession. Zdarzenia myszy kieruje tylko do własnego procesu. Aplikacja odbiera adresy plików przez CEF i Tauri. Nie wywołujemy bezpośrednio funkcji nasłuchującej w interfejsie.

Wynik: przed poprawką katalog nie trafiał na listę. Konsola wskazała odrzucony przez connect-src odczyt /__tauri_cef_drag_drop__. Po dopuszczeniu tylko tej ścieżki na hoście tauri.localhost próba paska bocznego przeszła dwukrotnie. Z dwóch jednocześnie upuszczonych obiektów tylko katalog ze spacją w nazwie trafił do projektów. Komunikat zawierał nazwę odrzuconego pliku note.txt. W polu wiadomości przeciągnięcie katalogu bez pomocy selektora dodało odwołanie ze ścieżką, bez załączania zawartości. Łącznie 3/3 w drugiej serii.

Dzienniki na Studio w /tmp/ade-622-47a0/chat559, podkatalogi dropNativeE559, dropBefore559, dropAfter559 i dropAfterB559. Próba dotyczy systemowego przeciągania z AppKit na macOS. Nie sprawdzała Eksploratora Windows ani menedżera plików w Linuksie.
