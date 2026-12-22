# Import definicji Workflows i poprawianie odpowiedzi agenta

Wiersze: AUTO-09, AUTO-10, AUTO-11

Data: 2026-12-22

Rewizja: ADE 0.1.138, Agent CLI 0.1.142, baza 31d2733e ze zmianami roboczymi. Odniesienie T3 Code 3f4e5a2, docs/user/workflows.md. Studio macOS. Podpisana Imports559.app SHA-256 `c0179f778d135216569538d749fc592552a82a7e4057d8229ac712408b353609`, autocli559 SHA-256 `5f7a73d5997521ac804d11f4dfe1b8c7dad86b6f45384ba96b37a11b48c86e49`.

Test: Playwright ade/web/e2e/automations.e2e.ts, 2/2 w 11,4 s w /tmp/ade-622-47a0/diff17/pj58.log. Próby na tymczasowym profilu, z testowym agentem ACP i rzeczywistym kompilatorem TypeScript CLI.

Wynik: obie próby przeszły.

1. W Definitions wybrano import z T3 Code. Podgląd nie utworzył pliku. Zmiana źródła po otwarciu podglądu zablokowała kopiowanie do czasu odświeżenia. Po zatwierdzeniu obie kopie zawierały tę samą odświeżoną treść. Mimo zadeklarowanych wyzwalaczy listy zadań i przebiegów pozostały puste.
2. Po kolejnej zmianie źródła UI i IPC odmówiły nadpisania pliku w ADE. IPC odrzuciło również ścieżkę z komponentem `..` i dowiązanie symboliczne.
3. Na pierwszą prośbę o wartość Schema.Number agent zwrócił napis. Stan przebiegu zmienił się na paused bez automatycznego ponowienia i bez błędnej wartości w historii. Po ręcznym wznowieniu ta sama sesja dostarczyła liczbę 42 i przebieg zakończył się sukcesem.

Zakres: import z `~/.t3/workflows` tworzy niezależną kopię na żądanie. ADE obserwuje zmiany we własnym katalogu. Zmiany po stronie T3 Code po imporcie nie synchronizują się automatycznie. Zgoda na uruchamianie wyzwalaczy jest osobna. Skrypt musi być samodzielny i używać obsługiwanego podzbioru T3, Effect i Schema. Brak obsługi zewnętrznych modułów oraz zdarzeń otwarcia issue i PR.

Powtórzenie kompletnego zestawu `ade/web/e2e/automations.e2e.ts` i `ade/web/e2e/workflow-cli.e2e.ts` na tych samych binarkach zakończyło się wynikiem 13/13 w 1,4 min w /tmp/ade-622-47a0/diff17/pj59.log. Próby objęły też lokalne komendy desktopowe, limity webhooków, przeładowanie definicji, checkpointy po ponownym uruchomieniu i sterowanie klawiaturą.
