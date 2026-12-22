# Pasek boczny, grupy i stany sesji

Wiersze: BAR-01, BAR-02, BAR-03, BAR-36, BAR-37, BAR-40, BAR-55, BAR-56, BAR-59, BAR-60, BAR-62

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `8631e907f6b4c0d955ba5966146caecddc40a0ea7ccfd456fd174bb893662dc5`, programu `a07580c3422653e24b835bff3577436327411283476a3e83950c1a6d3758b47a`.

Test: Playwright na spakowanej aplikacji z osobnymi katalogami HOME. Próby [paska](../../ade/web/e2e/sidebar-sections.e2e.ts), [działającego serwera](../../ade/web/e2e/sidebar-running.e2e.ts) i [grup](../../ade/web/e2e/sidebar-groups.e2e.ts). Serwer agent serve korzystał z lokalnych odpowiedzi modelu. Logi na Studio w `/tmp/ade-663-ui`.

Wynik: Przeszło 11 prób w bar666c-check.log i 6 w bar666c-groups-final.log. Potwierdzono podpis aplikacji i integralność ZIP. W ade/web przeszły typecheck, lint, fmt i 2626 testów, 2 pominięto (bar666c-final-*.log).

- BAR-01. Po przejściu między dwiema sesjami skrót chowa pasek. Wstecz i Dalej działają na pasku tytułu, po przywróceniu widoku wracają do panelu.
- BAR-02. Przeciągnięcie poniżej 64 px chowa panel zgodnie z progiem ¼ minimum w components/ui/sidebar.tsx T3. Uchwyt przy lewej krawędzi przywraca panel kliknięciem lub przeciągnięciem. Sprawdzono puszczenie przy x = −30, przerwanie gestu przez utratę fokusu i kolejną zmianę szerokości.
- BAR-03. Powłoka w terminalu w trybie raw odczytała po Ctrl+B bajt 02. Pasek pozostał widoczny do Cmd+B.
- BAR-36. W menu tytułu wybrano Never. Po ponownym uruchomieniu aplikacji i serwera zachował się znacznik wyboru. Ustawienie dotyczy jednej sesji i można je cofnąć. Z dwóch równie długo bezczynnych sesji tylko ta z domyślną regułą została automatycznie przeniesiona do Settled.
- BAR-37. W ustawieniach zwiększono liczbę opcji z pięciu do ośmiu. Próba dodania dziewiątej nie zmieniła listy, widoczny był limit. W czasie odpowiedzi wybrano preset. Sesja przeszła z Working do Snoozed przed końcem tury. Po wznowieniu strumienia serwer odnotował koniec tury i aplikacja wyświetliła odpowiedź.
- BAR-40. Sprawdzono anulowanie, potwierdzenie, cofnięcie i ponowną archiwizację. Po upływie pięciu sekund zniknęło Cofnij, sesji nie było na liście ani w wyszukiwarce. Przy trwającej turze Archive było niedostępne.
- BAR-55. Przełączenie Boring sidebar z palety zachowało stany sesji. Sprawdzono Pinned nad folderami, przypięty projekt przed pozostałymi, zwijanie folderu oraz Snoozed i Settled pod folderami.
- BAR-56. Po włączeniu dwóch linii w Labs zmierzono wysokość długiego tytułu względem wysokości linii oraz położenie następnego wiersza. Tytuł zajął dwie linie bez nakładania.
- BAR-59. Zwinięta grupa z błędem i nieprzeczytaną odpowiedzią pokazała błąd zamiast licznika. Edytor odrzucił same spacje, zapisał nazwę i ikonę, pokazał dziewięć różnych kolorów. Nowy wątek z menu grupy trafił do grupy.
- BAR-60. Przeciągnięto wątek z grupy i z powrotem oraz przesunięto cały blok. Pin, Unpin, Settle, Reopen, Snooze i Wake objęły obu członków. Sesja dodana do odłożonej grupy odziedziczyła późniejszy z dwóch terminów. W dodatkowej próbie z serwerem sesja oczekująca na zgodę pozostała w Active po dodaniu do odłożonej grupy, a prośba o zgodę była nadal widoczna (bar666c-waiting.log).
- BAR-62. Przed poprawką turkus dawał przezroczyste tło, a wszystkie próbki miały ten sam kolor (bar666b-groups.log). Po poprawce wyłączenie tła w Labs przetrwało restart. W drugim profilu tło pozostało turkusowe. W obu indeksach zachowano przypisania. Urządzenia symulowano przez dwa niezależne katalogi HOME na jednym Macu.
