# Historia przeglądarki, karty i pierwsze dodanie projektu

Wiersze: WEB-02, WEB-03, WEB-06, WEB-15, WIN-51, WIN-23, PRJ-23

Data: 2026-12-21

Rewizja: macOS arm64 na Studio, ADE 0.1.138. Program Browser640.app z kodem aplikacji z 435d0867 włączonym do 47a0e73e, SHA-256 pliku wykonywalnego f527f9a47446e4956628e48e18225e94418f7150342bdd750d85a50a6d96cdbc. Testy z 47a0e73e z rozszerzeniami w browser.e2e.ts i add-project.e2e.ts. Osobne katalogi domowe, lokalny HTTP i Git, symulowane odpowiedzi gh, bez logowania do konta.

Test: W ade/web uruchomiono Playwright na pliku wykonywalnym wskazanym przez ADE_APP. Polecenia i wyniki poniżej. Logi Studio w /tmp/ade-622-47a0.

- `bun run e2e e2e/browser` obejmuje browser-tabs, browser-web i browser. Wszystkie 15 prób przeszło (web622.log).
- `bun run e2e e2e/add-project.e2e.ts -g 'Add project opens|Local folder lists|GitHub repository looks'` przeszło 3/3 (prj622.log).
- `node_modules/.bin/vitest run src/browser src/add-project` przeszło 114/114 (web-unit.log).

Wynik: Sprawdzono zachowanie poniższych funkcji na macOS. Nie oceniano zgodności pikselowej ani pozostałych platform.

- WEB-15. Po otwarciu strony z wyniku narzędzia Page wpisano dwa inne adresy. Lista zawierała dokładnie dwie strony w odwrotnej kolejności. Wybranie starszej przeniosło ją na początek bez duplikatu. Forget usunęło jeden wpis, Clear usunęło całą sekcję. Test w [browser.e2e.ts](../../ade/web/e2e/browser.e2e.ts) przeszedł też samodzielnie (history2.log).
- WIN-51. [browser-tabs.e2e.ts](../../ade/web/e2e/browser-tabs.e2e.ts) wykazał wyciszenie grającej karty bez zmiany głośności elementu audio. Powrót z innej sesji i przeładowanie zachowały wyciszenie. Menu ponownie włączyło dźwięk.
- WEB-02. Skrót Cmd+L przeniósł fokus z natywnej strony do adresu. Własny szablon z %s przekazał do lokalnego serwera dwa słowa jako jeden parametr q. [Test ustawień](../../ade/web/src/browser-prefs.test.ts) sprawdził również adresy wszystkich sześciu wbudowanych wyszukiwarek bez wysyłania zapytań do internetu.
- WEB-03. Sprawdzono przechodzenie wstecz i dalej przyciskami myszy w dokumencie i na pasku, skróty przeładowania i zoomu, twarde odświeżenie z menu, zatrzymanie ładowania i ponowienie po niedostępności serwera.
- WEB-06. [browser-web.e2e.ts](../../ade/web/e2e/browser-web.e2e.ts) sprawdził rozmiar strony, uchwyty, obrót telefonu, tablet, powrót do pełnego obszaru i zmianę wyglądu. Dwa profile miały oddzielne cookies. Po restarcie zniknął katalog usuniętego profilu. Powrót do profilu wbudowanego po usunięciu wybranego domyślnego sprawdzono jednostkowo.
- WIN-23. Po starcie z pustym magazynem przycisk Add project otworzył cztery źródła. Po wyborze katalogu klawiaturą przycisk zniknął, projekt pojawił się w indeksie i edytor wiadomości był widoczny bez restartu.
- PRJ-23. [add-project.e2e.ts](../../ade/web/e2e/add-project.e2e.ts) sprawdził oddzielnie brak programu gh i brak logowania. Nieaktywna opcja wskazała instalację albo gh auth login. Niepełna nazwa i brak repozytorium pozostawiły pole do poprawy. Po lookup octo/demo potwierdzono adres i odczytano README z rzeczywistego klonu lokalnego.
