# Usypianie projektu

Wiersze: BAR-19

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Podpisana Sleep559.app na Studio, SHA-256 pliku wykonywalnego 57c847bf433ee0b6ef52ba94725539bab85f6473291ea0f89b9778ebb6967465.

Test: `bun run e2e e2e/projects.e2e.ts -g 'BAR-19|BAR-08|BAR-10'` oraz Vitest, TypeScript i oxlint. Dwa lokalne procesy ACP w katalogu testowym. Drugi proces czekał na sygnał zakończenia tury.

Wynik: 3/3 E2E w 11,7 s i 2747/2747 Vitest. W trakcie tury drugiej sesji polecenie odmówiło uśpienia i pierwsza sesja pozostała w tym samym procesie. Po zakończeniu tury zwolniło obie sesje. Kolejne polecenie do pierwszej sesji uruchomiło session/resume z poprzednim identyfikatorem. Test jednostkowy menu sprawdza dostępność Sleep project także dla ukrytego projektu.

Ograniczenia: jak przy automatycznej hibernacji, usypiane są bezczynne procesy lokalne obsługujące wznowienie. Prywatne lub zdalne sesje i terminale bez możliwości wznowienia pozostają otwarte.
