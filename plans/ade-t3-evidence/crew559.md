# Zadania, bramy i raporty koordynatora

Wiersze: AUTO-14, AUTO-15, AUTO-16

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, macOS ARM64, CrewApp559.app, SHA-256 ade-tauri `3af22652d2a53b3e543f85030b3c94340123837d3517f23046fe3fc82fc50f44`.

Test: `bun run e2e e2e/serve-peers.e2e.ts` z CLI webtools559 i kontrolowanym serwerem modelu. Logi na Studio w `/tmp/ade-622-47a0/` pod `chat559/coordinator559/log`, `crewcheck559-core.log`, `crewcheck559.log`.

Wynik: 3/3 E2E, 207 testów ade-core zaliczonych, 4 pominięte, 507/507 wybranych testów Tauri. Utworzenie koordynatora zakłada AGENTS.md, CREW.md, NOTES.md i reports/. Ponowne otwarcie zachowuje zmiany użytkownika. Próby powtórzenia nazwy i wskazania brakującej zależności zwracają błędy CLI. Oba zadania wykonały się w kolejności zależności, a raporty trafiły na dysk. Wiadomość drugiego agenta nie otworzyła bramy. Dopiero odpowiedź użytkownika umożliwiła pracę. Test `a_coordinator_lists_only_the_crew_that_needs_you_until_its_crew_is_shown` sprawdził filtrowanie załogi na pasku bocznym.

AUTO-16. Kolejny przebieg na QuotaB559.app, SHA-256 `413f3a7b4a6f7800b4f41fb658ad64c20ffc1552c044db88a0782e0a6e9b897e`. Po Escape CLI wysłało wiadomość do zatrzymanej sesji. Model otrzymał najpierw polecenie użytkownika wznawiające pracę, a dopiero w następnym żądaniu wiadomość z oznaczeniem pochodzenia od agenta. Wcześniejsza próba z aktywnym wątkiem sprawdza również zachowanie szkicu i brak uprawnień do akceptacji. Wynik 4/4 w `chat559/peersB559/log`. Test `cancellation_survives_reopen_until_a_turn_finishes_successfully` sprawdził oba warianty pisowni anulowania oraz błąd kolejnej tury. Sama kolejka jest przechowywana w pamięci, po restarcie odczytywana jest blokada z dziennika.
