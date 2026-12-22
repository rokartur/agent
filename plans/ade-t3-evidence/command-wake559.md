# AUTO-12 · Koniec komendy ACP i kontekst następnego promptu

Na Studio podpisana Notes559.app zaliczyła cztery scenariusze `ade/web/e2e/command-wake.e2e.ts` (4/4, 12,4 s, `wake12-c3.log`). Dwa izolowane adaptery ACP używały tego samego katalogu i identyfikatora sesji. Pierwszy uruchomił prawdziwy proces na PTY. Proces czekał do zakończenia kolejnej tury obu rozmów, wypisał 24 numerowane wiersze z przerwami i zwrócił kod 3. Tylko właściciel otrzymał wynik. Szkic pozostał nienaruszony.

- React wywołał jedną dodatkową turę z nazwą polecenia, kodem 3 i ostatnimi 20 niepustymi wierszami (5–24).
- Context zapisał zdarzenie bez osobnej tury. Następna wiadomość otrzymała wynik w bloku poprzedzającym treść użytkownika. Kolejna już go nie otrzymała.
- Powtórzenie Context po zamknięciu i wznowieniu aplikacji dało identyczny wynik dla lokalnego ACP.
- Ignore nie wygenerował ani zdarzenia, ani dodatkowej wiadomości.

W `ownershipTests559-core.log` na Studio zaliczono 350 prób, 6 pominięto. Test `only_the_owner_can_watch_an_acp_terminal_and_kill_cancels_the_watch` sprawdził identyfikację właściciela, brak podwójnego wywołania, ograniczenie liczby bajtów i ręczne zatrzymanie. Obsługa zakończenia odrzuca wyniki po 30 dniach, zmianie adresata i w trakcie otwartej tury. Nie przeprowadzano próby trwającej 30 dni.

Obowiązuje limit 16 KiB końcówki wyjścia i ewentualny mniejszy limit adaptera. Kolejka kontekstu mieści do 64 ostatnich wpisów i 64 KiB. Dla agent serve historia należy do serwera. Oczekujące lokalne notatki pozostają w pamięci okna ADE, nie przechodzą do innych klientów i mogą zniknąć po restarcie. Obserwacja samego procesu dotyczy lokalnych terminali ACP. Próby obserwacji PR są opisane oddzielnie.
