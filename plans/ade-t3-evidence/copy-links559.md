# Kopiowanie wiadomości i odnośników

Wiersze: CHAT-68
Data: 2026-12-22
Rewizja: Mac Studio, macOS ARM64, Details559.app SHA-256 144a8face55e05e90db8c569273075889ea86e5ada6a10f09d4e4717ebd3c01a.
Test: e2e/transcript.e2e.ts z filtrem CHAT-68, desktop-prompt-link.test.ts i pełny Vitest. Logi Studio w /tmp/ade-622-47a0/chat559/chat68b559/log i /tmp/ade-622-47a0/detailscheckB559.log.
Wynik: 2/2 w oknie i 2693/2693 w Vitest. Przechwycony zapis Clipboard API zawierał tekst wiadomości, odpowiedź lub link do promptu zależnie od kliknięcia. W wiadomości z odwołaniem do prywatnego pliku z kluczem w formacie T3 odnośnik zawierał wyłącznie tekst polecenia. Test jednostkowy sprawdził kilka odwołań, obie składnie ścieżek, link z dostawcą, link do istniejącej rozmowy i brak linku po usunięciu jedynego elementu. Użyto sztucznych identyfikatorów i schowka w pamięci.

Filtr dotyczy odwołań do zabezpieczonych kluczy. Nie usuwa tekstu świadomie wklejonego bez zabezpieczenia.
