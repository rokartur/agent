# Sterowanie Workflows i zatwierdzanie wyzwalaczy

Wiersze: AUTO-10, AUTO-11

Data: 2026-12-22

Rewizja: ADE 0.1.138, Agent CLI 0.1.142, baza 31d2733e ze zmianami roboczymi. Odniesienie T3 Code 3f4e5a2, docs/user/workflows.md. Studio macOS. Podpisana Hostnames559.app SHA-256 `8e847aa13b4c07f04e13ff50b15e150821b93e36b914bc7475e45273ae88c1fe`, autocli559 SHA-256 `4604bec381a33029d96550da50a6a0fdb11f26286d0391d8a3b703539ac4c788`.

Test: Playwright ade/web/e2e/automations.e2e.ts i ade/web/e2e/workflow-cli.e2e.ts, dwa nowe przypadki w /tmp/ade-622-47a0/diff17/pj55.log, 2/2 w 19 s. Vitest automations-model.test.ts oraz automations-views.test.tsx z późniejszą poprawką etykiet i przycisku ponowienia, 40/40 w tcAUTOts6test.log, typecheck OK.

Wynik: uruchomiono drugą instancję binarki desktopowej z argumentem workflow i osobnym profilem. Komendy przechodzą przez istniejące prywatne gniazdo właściciela aplikacji. Wyłączone Workflows odrzuciło list. Po aktywacji sprawdzono poniższe przypadki.

1. Komenda start odrzuciła niedozwoloną ścieżkę i próbę narzucenia polecenia przy starcie. Ponowienie start z tym samym kluczem zwróciło pierwotny identyfikator. Lista filtrowała po stanie, tagu i temacie, a show zwróciło wynik.
2. Komenda questions ograniczyła listę do danego rodzaju pytania. Signal bez wymaganego uzasadnienia nie przeszedł. Po poprawnej odpowiedzi sygnał wysłany wcześniej na kanał odebrał dokładnie jeden przebieg. Kolejny czekał na osobny sygnał po identyfikatorze i nazwie kroku. Withdraw zwróciło None w ask, cancel utrwaliło powód i zablokowało resume. Ustawienie wartości przez store set, odczyt przez store list i ze skryptu oraz wznowienie nieudanego kroku przez resume dały oczekiwany wynik 42.
3. Komenda hooks zwróciła adres webhooka. Zwykły zapis TypeScript nie włączył zadań. Dopiero Save and enable triggers utworzyło dwa harmonogramy, co dziesięć minut, o 11.30 w poniedziałki i środy oraz webhook. Test wysłał prawdziwe żądania HTTP po pętli zwrotnej. Wartości Authorization i token nie trafiły do przebiegu, ponowiona dostawa X-GitHub-Delivery nie uruchomiła kolejnej pracy. Po zmianie skryptu przez zewnętrzny edytor silnik odmówił wykonania zmienionego kodu. Zwykły zapis cofnął zgodę na wyzwalacze i unieważnił adres HTTP (404). Próg 1 MiB i 429 po 60 żądaniach opisuje awork.md.
4. Próba komponentu pokazała etykiety wykonanych kroków, tagi i temat bez wartości wyników. Oczekiwanie na sygnał kanału nie powodowało pojawienia się w Needs you. Przycisk Resume pozwala pominąć odliczanie po błędzie kodu.

Zakres: sprawdzono lokalny interfejs `ade-tauri workflow` na macOS. Wymaga otwartej aplikacji. Dla Windows pozostaje widok Workflows. W teście sprawdzono zapis obu harmonogramów, fizycznie wyzwolono webhook. Wbudowany interfejs skryptów obsługuje podzbiór API T3. Definicje leżą w katalogu profilu ADE. Brak automatycznego importu plików z profilu T3 Code, bibliotek Effect z zewnątrz oraz wyzwalaczy otwarcia issue i PR.

Powtórzenie całego zestawu obu plików Playwright na tej samej wersji Hostnames559.app i autocli559 zakończyło się wynikiem 11/11 w 1,2 min (pj56.log).

[Próby sterowania, limitów HTTP i ponowień](workflow-runs559.md) oraz [kroki i wznowienie TypeScript](workflow-steps559.md) opisują pozostałe warunki. Próby na serwerze lokalnym objęły odpowiedzi HTTP 413 i 429.
