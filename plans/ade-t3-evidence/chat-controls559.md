# Projekt, gałąź i komputer nowej sesji

Wiersze: CHAT-12, CHAT-13, CHAT-14
Data: 2026-12-21
Rewizja: ADE 0.1.138, Studio, macOS ARM64. Dzienniki znajdują się na Studio w `/tmp/ade-622-47a0/win559/`.
Test: W `ade/web` wykonano `bunx playwright test e2e/workspaces.e2e.ts e2e/environments.e2e.ts -g 'branch shortcut|host shortcut|workspace shortcuts|one session spans|a chosen ref' --timeout 85000` na podpisanych paczkach z osobnym katalogiem domowym dla każdej próby. Komenda `bunx vitest run src/environment-ipc.test.ts src/keys.test.ts src/worktrees.test.ts src/worktrees.test.tsx src/environment-model.test.ts` dała 90/90 (`chat-vitest2.log`). Kontrola `bunx tsc --noEmit` i oxlint zmienionych plików przeszły.
Wynik: Na podpisanej paczce Read559.app, SHA-256 `8d17b075f5e523d469d20630861b89ec490877de3af79c6dc3c1e04a8764dc26`, przeszło 6/6 testów w 55,2 s (`chat-read.log`). Pierwsze uruchomienie na Media559 przy 1100 px przekroczyło limit czasu zamykania aplikacji. Powtórki na Links559 oraz Read559 przeszły.

## CHAT-12

Cmd+Shift+X otworzył tryb New worktree w projekcie obejmującym trzy repozytoria. Nowa sesja zawierała wybrane web i api, a pomijała other. Cmd+Shift+L wskazał istniejący katalog prior z gałęzią stable. Po zatwierdzeniu nowa sesja miała ten katalog w indeksie, a oryginalny checkout pozostał na main. Dla sesji w `.agents/app/scratch` brak przycisku wyboru obszaru, a skrót wyświetlił wskazówkę dotyczącą otwarcia lokalnego projektu. Próby na 720 i 1100 px objęły też wybór gałęzi, wycofanie zgody na skrypt, zachowanie szkicu i ponowną akceptację. Git działał na tymczasowych repozytoriach.

## CHAT-13

Pierwsza próba na Media559 wykazała, że modal zasłaniał menu kontekstowe w portalu dokumentu. Menu używa teraz natywnego popover wewnątrz okna wyboru gałęzi. Na Read559 Cmd+Shift+G otworzył listę referencji. Po wybraniu stable prawy przycisk i Copy branch name zapisały dokładnie stable w testowym schowku strony. Podczas generowania odpowiedzi przez agenta testowego skrót wyświetlił ostrzeżenie, a formularz zmiany gałęzi pozostał zamknięty. Git potwierdził pozostanie na main.

## CHAT-14

Cmd+Shift+H otworzył listę komputerów. Zapisany mini miał etykietę Offline i wyłączony przycisk. Także bezpośrednia komenda `/env mini` pokazała komunikat o niedostępności i zachowała bieżący wątek. W teście do `composer.cycleHost` przypisano Cmd+Shift+U. Skrót przeniósł fokus na dostępny localhost. Dopiero Enter utworzył sesję z oczekiwanym projektem i poleceniem `agent serve --on localhost`. Ta próba wykorzystywała symulowaną sieć Tailscale i sprawdzała utworzenie sesji, bez wysyłania zapytania do modelu. Test jednostkowy sprawdził również zniknięcie komputera po otwarciu listy, błąd odświeżenia i start lokalny bez pytania sieci.
