# Przeniesienie katalogu i ponowne otwarcie sesji

Wiersze: DOC-03, DOC-07
Data: 2026-12-22
Rewizja: Studio macOS ARM64, VisualRpc559.app SHA-256 568f97911af19bca73b88a6ee10927575bc17f91d1c9305df2e60b081cf1847c, agent 0.1.142 SHA-256 307469e708a64d917066b91e338af21c37134a6fee96ead052f2c12c70f793e7.
Test: Playwright na Studio w ade/web, serve-information.e2e.ts z filtrem DOC-03, serve-controls.e2e.ts z filtrem „gate project prompts”, serve.e2e.ts z filtrem DOC-07|DOC-06.
Wynik: 4/4. Logi w /tmp/ade-622-47a0/chat559/{doccopyC559,doctrustA559,docdiskA559}/log.

Po skopiowaniu .agents i usunięciu źródła model testowy otrzymał zapisane instrukcje. Lista kont pokazała nazwę bez wartości klucza. Zachowały się wyłączony serwer MCP, prywatna wtyczka, profil, umiejętność, prompt i workflow. Oddzielny test /trust i /untrust sprawdził instrukcje, komendy i hooki projektu przed przyznaniem zaufania i po jego cofnięciu. Zgoda na wykonanie hooka w trybie Ask pozostaje osobną decyzją.

Dla sesji agent serve zakończono pierwotny proces, odczytano zapisany wątek przez okno i wykonano drugą turę. Terminal dostał tę samą wiadomość, a model dostał wcześniejszy kontekst bez powtórnego żądania pierwszej odpowiedzi. Obie tury trafiły do dziennika CLI. Żaden z czterech tekstów nie znalazł się w pliku sesji okna. Źródła implementacji to cli/src/tui/worker.rs i ade/tauri/src/ipc.rs (Sessions::records, local_records). Lustro w pamięci działa dla sesji CLI. Osobne sesje dostawców ACP mają własne zapisy.
