# Wybór modelu, poziomu rozumowania i ustawień z klawiatury

Wiersze: KEY-24, PKEY-08
Data: 2026-12-21
Rewizja: 31d2733e ze zmianami roboczymi. Studio, Models559.app SHA-256 `baa9c40228d3c78c95d9e25a5107959958218366fb57a5d0c2d8f9562ab79a2e`, CLI SHA-256 `d207eff77f1fc390e0f7e5e2e449c11cf0e03468800e563acb0dee105b9165b0`.
Test: Playwright na Studio, `ade/web/e2e/serve-model-keys.e2e.ts`, dodatkowo próba PKEY-07 z `ade/web/e2e/serve-controls.e2e.ts`. Rzeczywista aplikacja i CLI z tymczasowym katalogiem domowym oraz lokalnym serwerem HTTP symulującym odpowiedzi dostawcy. W katalogu cli wykonano `cargo test --locked --bin agent tui::tests::window::`.
Wynik: 2/2 próby wyboru i ustawień, 1/1 regresja panelu wysiłku, 31/31 testów okien CLI. Logi Studio w `/tmp/ade-622-47a0/cmd559/` pod ścieżkami `run-9oTP/run.log`, `run-UWXV/run.log` i `pkey/window.log`.

W /model pisanie filtruje wyniki. Enter przy pustej liście nie wybiera modelu. Strzałki góra i dół przenoszą wybór, lewo i prawo zmieniają poziom rozumowania, a zmiana wiersza usuwa niezapisany poziom. Esc zostawia dotychczasowe ustawienia. Enter zatwierdza drugi model z poziomem medium. Test sprawdza widok, zapis w settings.json i model użyty w ostatnim żądaniu HTTP.

Tab przypina i odpina, zachowując fokus filtra. Test sprawdza pełne klucze w pinned_models, kolejność i dwa przełączenia Ctrl+P bez utraty szkicu. Po odpięciu obu modeli Ctrl+P pozostawia poprzedni wybór. CLI oddzielnie sprawdza pustą listę, pomijanie niedostępnych modeli, odrzucenie niewspieranego wysiłku i brak uprawnienia do zapisu przypięć w zarządzanym oknie.

W /theme End wybiera ostatnią wartość, pomijając powrót do ustawień. Esc anuluje wybór. Po ponownym otwarciu Home, strzałki i Enter zapisują dark, co test potwierdza w pliku i w panelu.
