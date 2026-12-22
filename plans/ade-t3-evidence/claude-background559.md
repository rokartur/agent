# Kompaktowanie Claude w tle

Wiersze: AGT-08

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. Guard559.app, SHA-256 9058cdef632f9123b696b829c58f549cddcac9149b3cff7572b245a6802f6313.

Test: `bun run e2e e2e/provider-profile.e2e.ts --workers=1 --timeout=32000 --grep AGT-08` oraz wcześniejsza weryfikacja progów w claude-idle559.md.

Wynik: 5/5 w 14,9 s. Tryby onReturn (Keep i Compact), beforeCacheExpires i off, akceptacja ostrzeżenia Labs i utrwalenie przełącznika po restarcie. Tylko beforeCacheExpires włączył idleCompaction, a off wyłączył zarówno tę opcję, jak i precomputeCompactionEnabled pomimo aktywnego przełącznika Labs. W pozostałych przypadkach sesja otrzymała zgodę na przygotowanie podsumowania. Wyraźne false w pliku settings.json profilu Claude zablokowało przygotowanie podsumowania mimo zapisanej zgody Labs.

Zakres: lokalny adapter ACP odczytał rzeczywiste parametry wznowienia. Harmonogram, tworzenie i wykorzystanie podsumowania pozostają po stronie Claude. Nie korzystano z płatnego konta ani nie czekano na wygaśnięcie zewnętrznej pamięci podręcznej.
