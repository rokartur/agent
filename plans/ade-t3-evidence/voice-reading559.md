# Odczyt odpowiedzi od wybranego słowa

Wiersze: VOX-09
Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, macOS, podpisana McpApp559.app (SHA-256 481e820c801d29e72f4ecd5c7d95f828c585d1f3ad8e2add47e07110d3a3d23b). Chromium w oknie CEF, Playwright, testowy syntezator ze zdarzeniami granicy słów. Sprawdzono sterowanie i pozycjonowanie, bez oceny jakości głosu.

- W e2e/voice.e2e.ts obie próby VOX-09 oraz test „a reply is read aloud” przeszły. Na 100 akapitach odczyt odsłania początek, podświetla słowo i przyjmuje kliknięcie w inne słowo tej samej wypowiedzi. Ręczne przewijanie zatrzymuje automatyczne podążanie. Po kolejnej granicy słowa podświetlenie się zmienia bez przewijania. Powrót odsłania bieżące słowo. Zmiana sesji wyłącza syntezator, zamyka pasek i usuwa podświetlenie.
- „Read from here” zaczyna od zaznaczenia i pomija kod. Test obejmuje również dalszą prozę po bloku. Pasek obsługuje pauzę, wznowienie, prędkość, zatrzymanie i świadome wyłączenie pomijania kodu. Regresja paska zaznaczenia z e2e/transcript.e2e.ts zaliczona.
- 30/30 Vitest dla read-aloud i read-aloud-bar. W pierwszej próbie Sweep559 zaznaczenie było poza widokiem wskutek przypinania do końca listy. Po zwolnieniu przypięcia w McpApp559 test przeszedł.

Test: Playwright w oknie ADE oraz Vitest na Studio, zakres opisany powyżej.

Wynik: Wymienione próby zakończyły się powodzeniem przy kontrolowanych źródłach dźwięku.
