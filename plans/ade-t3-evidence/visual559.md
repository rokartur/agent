# Podgląd HTML w rozmowie

Wiersze: CHAT-73, CHAT-75
Data: 2026-12-22
Rewizja: Mac Studio, macOS ARM64, PreviewNav559.app SHA-256 fe57f52cbdd1ebcab4efa7745f022e9bd2eeed8439cb9329151152782b8ee76f.
Test: e2e/transcript.e2e.ts z filtrem `CHAT-73|CHAT-75`. Log na Studio w /tmp/ade-622-47a0/chat559/visualB559/log.
Wynik: 2/2. Po 50 dalszych turach miniatura prowadzi do oryginalnego wiersza. Pełny widok zamyka Escape. Po End, zamknięciu miniatury i Home oryginalna treść nadal jest widoczna. Dodatkowy test potwierdził zapamiętanie szerokości i synchronizację motywu.

Na Studio w VisualRpc559.app (SHA-256 568f97911af19bca73b88a6ee10927575bc17f91d1c9305df2e60b081cf1847c) powtórzono oba testy i dodano wywołanie html_render. Wynik 3/3 w 16,1 s, log /tmp/ade-622-47a0/chat559/visualrpcA559/log. Kontrolowany proces ACP uruchomił prawdziwy serwer stdio przekazany przez aplikację. Po initialize i tools/list wywołał tools/call, przekazał zasób do rozmowy i zweryfikowano jedną ramkę także po restarcie. Skrypt i lokalny adres HTTP obrazu zostały usunięte. Test thread.test.ts obejmuje klienta spłaszczającego wynik do tekstu, w tym brak ramki przy błędzie.

Serwer udostępnia tylko html_render w lokalnych, nieprywatnych sesjach ACP. Przyjmuje samodzielny dokument do 48 KiB po zakodowaniu, bez dostępu do plików. Nie oferuje html_preview ani wczytywania ścieżek z dysku. CHAT-74 pozostaje otwarte.
