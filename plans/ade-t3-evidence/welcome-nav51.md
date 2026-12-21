# Pierwsze uruchomienie i karty panelu na Studio

Wiersze: WIN-30, WIN-31, WIN-32, WIN-33, WIN-34, WIN-36, WIN-50, WIN-53, WIN-54, WIN-55, WIN-46, WIN-52, WIN-42, WIN-43, WIN-47

Data: 2026-12-21

Rewizja: 0f671972cccd99a23e75447e19194781da4b5e05 z lokalnymi zmianami, ADE 0.1.138. [Porównanie z T3 Code 6517](onboarding.md).

Test: Playwright na macOS ARM64 z osobnym katalogiem domowym dla każdej próby. Procesy testowe zastępowały npm, gh, Claude i otwieranie przeglądarki. Test nie instalował pakietów ani nie korzystał z prawdziwego konta.

Wynik: nav51-onboarding.log 14/14 na nav49, nav51-extra.log 14/14 na nav50 po rozszerzeniu asercji. W nav51-review.log dodatkowe 2/2 na nav50 po sprawdzeniu przycisku Review all. Testy modelu interfejsu w nav50-check.log i modułu Rust w nav44-linux-menu.log.

## [Powitanie](../../ade/web/e2e/onboarding.e2e.ts)

- WIN-30. Pierwsze otwarcie bez projektów, start bez agenta, zapis onboarding_completed_at i restart bez powitania. Settings → About → Open: Welcome page wraca do powitania.
- WIN-31. Położenie wierszy potwierdza kolejność Claude Code, Codex i Antigravity. Dalej dostępne jest Add more agents. Brak CLI prowadzi do Install, zgodnie z [testem modelu](../../ade/web/src/onboarding-model.test.ts).
- WIN-32. Przed zatwierdzeniem widać polecenie i pusty dziennik npm. Po błędzie 403 z kodem 1 widać wyjście, a Retry zapisuje drugie wywołanie polecenia.
- WIN-33. Przez sekundę przed Open nie zarejestrowano otwarcia URL. Po kliknięciu adres otworzył się raz. Dostępne są Other ways to sign in i terminal. Wprowadzenie kodu kończy logowanie.
- WIN-34. Cancel pozostawił ustawienia bez zmian i zakończył żywy proces instalatora. Testy Rust sprawdzają też zatrzymanie logowania Codex i dołączenie do trwającej instalacji.
- WIN-36. Repozytorium z trzema rozmowami zaznaczone, Downloads pominięte. Hide i Review all 1 zachowują wybór. Po powrocie projekt jest odznaczony, ponowny wybór nie duplikuje rozmów. Model sprawdza próg 30 dni i trzech rozmów, a osiem testów skanera Rust obejmuje Claude, Codex, Pi i wykluczenia katalogów roboczych.

## [Karty](../../ade/web/e2e/panel-tabs.e2e.ts)

- WIN-50. Schowek testowy otrzymał pełną ścieżkę two.txt. Menu Diff nie oferuje Copy path.
- WIN-53. Następna i poprzednia karta oraz Ctrl+Tab przywróciły edytor z niezapisanym tekstem i przewinięciem 1000 px.
- WIN-54. Podział w prawo, w dół i przeciągnięcie do krawędzi pozostawiły oba edytory z ich zmianami. [Rejestr poleceń](../../ade/web/src/keys.ts) zawiera oba kierunki.
- WIN-55. Cmd+W i Close others zamykają karty plików. Po próbach zamknięcia kart głównych nadal jest po jednej karcie Chat, Files i Diff.

## Zamykanie kart i terminala

Na nav51 w nav51-close.log przeszło 10/10 prób, pięć przypadków po dwa razy. Użyto [testów kart](../../ade/web/e2e/panel-tabs.e2e.ts) i [testów terminala](../../ade/web/e2e/window.e2e.ts) z rzeczywistym /bin/sh w katalogu testowym.

- WIN-46. Shift i kliknięcie zaznaczyły trzy pliki. Cmd+W zamknęło cały zakres. W terminalu po tym samym skrócie powłoka wykonała kolejne polecenie bez przywracania fokusu.
- WIN-52. Close selected tabs usunęło dwa zaznaczone pliki, Close zamknęło trzeci. Sprawdzono też Close others, Close to the right i Close all. Przy domyślnych ustawieniach po Keep open powłoka nadal wykonała polecenie, po Close terminal karta zniknęła. Z confirmTerminalClose wyłączonym w preferencjach urządzenia zamknięcie działającej powłoki z menu nie wymagało odpowiedzi.

## [Wymiary panelu](../../ade/web/e2e/panel-layout.e2e.ts)

Na macOS ARM64 nav51 w nav51-panels.log przeszły 3/3 próby oraz 3/3 powtórki nowego przypadku w nav51-panels-repeat.log. Test zmienia preferencję w pamięci lokalnej urządzenia i przeładowuje widok. Wymiary to piksele CSS.

- WIN-42. Cmd+Alt+B ukrywa panel i przywraca go z szerokością 480 px. Przełączenie rozmowy odczytuje szerokość właściwej sesji.
- WIN-43. W [teście skrótów](../../ade/web/e2e/keys.e2e.ts#L173) Cmd+Alt+E powiększa panel, a przywrócenie zwraca pierwotny wymiar. Przy szerokości okna 720 px po powiększeniu, przywróceniu i zamknięciu panelu można kliknąć pole wiadomości, odzyskać fokus i odczytać niezmieniony szkic.
- WIN-47. Przy szerokości okna 1440 px dwie rozmowy miały panele 480 i 510 px, po włączeniu współdzielenia obie miały 600 px. Po wyłączeniu współdzielenia kolejno sprawdzono 510 i 480 px. Osobna próba sprawdza zmianę szerokości klawiaturą i przywrócenie domyślnych 540 px.
