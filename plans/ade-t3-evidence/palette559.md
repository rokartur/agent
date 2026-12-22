# Paleta poleceń, wyszukiwanie i podmenu

Wiersze: NAV-12, NAV-14
Data: 2026-12-22
Rewizja: 31d2733e ze zmianami roboczymi na Studio. EventNav559.app SHA-256 `6c5555369c0552a0796d115ee8ed12ae14a729b6a82473b452d17ae804ec80f3`.
Test: na Studio `bun run e2e e2e/palette-navigation.e2e.ts --workers=1 --timeout=39000`, `bun run test src/palette-model.test.ts`, typecheck i oxlint.
Wynik: 3/3 E2E w 16,8 s, 2/2 Vitest oraz kontrola typów i lint bez błędów.

Wyszukiwanie po Mod+K uwzględniło tytuł, katalog projektu, gałąź tymczasowego repozytorium i numer powiązanego PR. Dla frazy w cudzysłowie wynik z dodatkowym wyrazem w środku odpadł. Wpisywanie, zamknięcie i ponowne otwarcie palety pozostawiły nietknięty szkic. Wybór wyniku przełączył rozmowę.

Druga próba połączyła dwie rzeczywiste, izolowane aplikacje przez adres pętli zwrotnej. Z uprawnieniem tylko do odczytu i wyłączonym udostępnianiem PR sesja prywatna oraz powiązania PR pozostały niewidoczne. Wyszukanie gałęzi i frazy w wiadomości znalazło właściwą sesję. Otworzył się zdalny transkrypt do odczytu. Tekst zapytania pozostaje w pierwszym oknie. Dla połączeń wykorzystywane są istniejące odczyty list i wiadomości.

Trzecia próba potwierdziła siedem grup, zablokowaną akcję z uzasadnieniem i brak efektu po Enter, menu projektu i wybór motywu Grove. Backspace najpierw usuwał znak, a przy pustym polu cofał do głównej palety. Stopka wskazywała skrót. Vitest sprawdził dziedziczenie blokady przez wszystkie dzieci oraz przywrócenie ich własnych stanów po odblokowaniu. Grupa portów w tej próbie była pusta. Samo działanie przekierowania jest osobnym kryterium WEB-13.
