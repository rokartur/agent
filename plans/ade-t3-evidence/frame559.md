# Obrazy w podglądzie odpowiedzi oraz kompozytor linii

Wiersze: CHAT-74, WIN-65
Data: 2026-12-22
Rewizja: Studio macOS ARM64, Frame559.app, SHA-256 ade-tauri 0f236a54870505cd6c8300d1b12395fb1effd3e05a50d9a68f4bf33da7df2d69.
Test: bun run e2e e2e/transcript.e2e.ts -g CHAT-74 --repeat-each=6 oraz bun run e2e e2e/window.e2e.ts -g WIN-65. Dzienniki Studio /tmp/ade-622-47a0/chat559/imageE559/log i chat559/lanesE559/log.
Wynik: 6/6 testów obrazu oraz 3/3 testów kompozytora linii. Test Rust ipc::visual::tests::local_images_are_bounded_and_confined_to_the_workspace przeszedł na Studio w imagesTests559.log.

Wcześniejsza ramka w dwóch z pięciu przebiegów pozostała bez obrazu po zbyt wczesnym otwarciu dokumentu. Teraz ramka czeka na wynik odczytu. Każde powtórzenie najpierw sprawdziło odmowę IPC w trybie ask, potem załadowanie obrazu w pełnym dostępie, zmiany motywu oraz brak źródeł z sieci lokalnej, pętli zwrotnej i spoza projektu. Test pozytywny sprawdza widoczny obraz przed osobnym wywołaniem IPC.

Agent obsługuje maksymalnie 12 ścieżek do PNG, JPEG, GIF i WebP w katalogu sesji, łącznie 4 MiB na podgląd. Sesje zdalne i prywatne nie czytają tych plików. Ramka nadal blokuje skrypty i wszystkie połączenia sieciowe.

W linii sprawdzono wysyłanie do następnej i nowej sesji bez przełączania głównej rozmowy, pierwszy prompt w nowym worktree po ręcznym wyborze New worktree i Create session oraz aktualizację ustawień przez drugie okno.
