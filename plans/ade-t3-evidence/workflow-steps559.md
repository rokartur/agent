# Trwałe kroki TypeScript i wznowienie po zamknięciu okna

Wiersze: AUTO-09, AUTO-10

Data: 2026-12-22

Rewizja: ADE 0.1.138, Agent CLI 0.1.142, baza 31d2733e ze zmianami roboczymi. Odniesienie T3 Code 3f4e5a2, docs/user/workflows.md. macOS Studio, podpisana Durable559.app SHA-256 `9476134078aa06c21e77698d38ba13a1a9facec0e51d6c4ddf2fa4a444542213`, durableCli559 SHA-256 `29da5a7dbac0ff51e68eb0c72198d1a7a336ff226cc512805a024f0e7e3a8155`.

Test: Playwright ade/web/e2e/automations.e2e.ts 2/2 w 9,8 s, /tmp/ade-622-47a0/diff17/pj54.log. W /tmp/ade-622-47a0/autocli559/wflint2.log clippy --all-targets --locked -- -D warnings, cargo build --locked i cargo test --locked --bin agent agent::workflow::durable 2/2 na kopii z poprawką process::canonicalize.

Wynik: użytkownik wpisuje Ship.ts w Definitions, edytuje typ zmiennej i zapisuje szablon. Po wczytaniu wejścia JSON i ukończeniu kroku kodu pojawiło się pytanie bez sesji. Po wyłączeniu Labs, zamknięciu ADE i uruchomieniu tego samego profilu pytanie pozostało otwarte. Odpowiedź Continue nie uruchomiła agenta do chwili ponownego włączenia Workflows. Po wznowieniu przebieg zachował pierwotny wynik kroku, odpowiedź, sesję lokalnego agenta testowego i jego wynik. Druga próba potwierdziła odmowę zarezerwowanego prefiksu @pool:, pierwsze ponowienie błędu kroku kodu po pięciu minutach i brak startu następnego agenta. Pozostałe przedziały 20 i 80 minut obejmuje test zegara silnika opisany w awork.md.

Test CLI dodatkowo zweryfikował ponowne użycie istniejącego wyniku, zagnieżdżenie pytania w puli, tytuł, odmowę niepoprawnego wejścia, importów modułów i źródła powyżej 512 KiB, brak dostępu do process i require oraz przerwanie pętli. OXC 0.110 tłumaczy TypeScript na JavaScript. Kod wykonuje istniejący QuickJS. W pomiarze cargo build --release --locked na kopiach tej samej bazy CLI plik wykonywalny wzrósł z 9 005 328 do 10 347 360 B. Deklarowany minimalny Rust pakietów według cargo metadata wzrósł z 1.87 do 1.90. Próby wykonano na Rust 1.99.1.

Zakres: podzbiór T3, Effect i Schema oraz samodzielny moduł z export default. Źródła trafiają do profilu ADE. Edycja wersji pliku w trakcie przebiegu wymaga odtworzenia poprzedniej treści przed wznowieniem. Nie zweryfikowano pełnej biblioteki Effect, importów pomocników, usług zdalnych ani wyzwalaczy issues i PR.
