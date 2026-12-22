# Zgody subagentów w rozmowie nadrzędnej

Wiersze: CHAT-40
Data: 2026-12-22
Rewizja: Studio macOS ARM64, Child559.app, SHA-256 ade-tauri 8c628c5167ffd58b7784d19e271828eca5322b4b302794da7488d9afdb6936e6.
Test: bun run e2e e2e/child-approvals.e2e.ts oraz testy Rust ipc::approvals.
Wynik: 1/1 w oknie i 947/947 w wybranych modułach Tauri. Osobno uzupełniono ochronę kart przed niestandardowym CSS.

CHAT-40, Studio, 2026-12-22. Podpisana Child559.app, prawdziwy kanał ACP z dwoma kontrolowanymi procesami testowymi, bez wykonywania wyświetlanego polecenia.

* 1/1 w ade/web/e2e/child-approvals.e2e.ts, win559/child40-1.log. Obie sesje zgłosiły ten sam identyfikator JSON-RPC i tę samą treść. Dwie karty w wątku nadrzędnym nosiły nazwy Inspector i Reviewer. Odrzucenie prośby Reviewer usunęło tylko jego kartę. Inspector dostał wyłącznie osobną pozytywną odpowiedź. Niewysłany tekst szkicu rodzica nie zmienił się.
* Wywołania z tokenem innego dziecka, innym rodzicem, niedostępną opcją i ponowne użycie tokena po rozstrzygnięciu zostały odrzucone. Serwer wiąże generację zgody z aktywnym żądaniem i relacją w indeksie. Nie przekazuje kart sesji prywatnych, bocznych, zarchiwizowanych, zdalnych ani z ukrytego projektu.
* 947/947 Tauri, imagesTests559.log, w tym testy ipc::approvals dla relacji, powtórzenia i wymiany stanu. Vitest 47/47 w win559/child40-unit.log. Dla ACP zagnieżdżonego w jednej sesji test thread.test.ts wiąże zgodę z identyfikatorem rodzica lub kroku tylko w bieżącej turze. tsc i oxlint bez błędów.
