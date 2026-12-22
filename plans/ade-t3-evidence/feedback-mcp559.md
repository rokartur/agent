# Ochrona podglądu raportu przed zapisem

Wiersze: OPS-12

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. macOS ARM64, FeedbackSafe559.app, SHA-256 9a45e7b9cef1ec441ece650ebd802fa43ac43c60aa5c5235c0abc2ca2115a14b.

Test: W aplikacji z oddzielnym katalogiem domowym klient MCP na localhost wywołał agent_feedback dla kontrolowanej rozmowy. Sprawdzono kartę w oknie i feedback list --json z pliku wykonywalnego Agent po zamknięciu okna. Dzienniki Studio w /tmp/ade-622-47a0 to chat559/feedMcpA559/log (wykrycie błędu), chat559/feedMcpD559/log (poprawiona aplikacja), feedRustA559.log oraz feedbackWebB559.log.

Wynik: Przed zmianą reports.json zawierał podgląd z treścią rozmowy przed decyzją użytkownika. Po zmianie plik nie powstaje do chwili zapisu. Inny raport w trybie auto nie zawierał ani tekstu rozmowy, ani treści podglądu. Dopiero po włączeniu opcji dołączenia rozmowy i zatwierdzeniu pierwszy raport zawierał tekst. W obu przypadkach usunięto testowy klucz. Tryb off zablokował nowe zgłoszenie bez zmiany pliku, po powrocie do on-request CLI pokazał dwa raporty. Przeszły 4/4 testy okna i CLI, 63/63 testy Rust oraz 2754/2754 testy frontendu. Limit śladu to 16 000 bajtów po serializacji. Test migracji sprawdza przeniesienie dawnych podglądów z pliku do pamięci przy pierwszym odczycie kart oraz zapis po decyzji bez dołączania tekstu.

Zakres: Po zamknięciu procesu niezapisany podgląd wygasa. Użytkownik może skopiować zatwierdzony raport i samodzielnie przesłać go przez formularz błędu rokartur/agent. Test sprawdza adres formularza bez danych rozmowy. Nie opublikowano zgłoszenia testowego. Nadal brak automatycznej wysyłki do docelowej usługi Agenta. Nie użyto usługi T3.
