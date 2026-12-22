# Wybór wysiłku w kompozytorze

Wiersze: CMD-14
Data: 2026-12-22
Rewizja: 31d2733e ze zmianami roboczymi na Studio. Rew559.app SHA-256 `de3eaa2f24d324d5bb03e7ef30edad17d5c32990060c5dd519437d633370d4ea`, Agent CLI SHA-256 `e5743d66da2c475820fe4c1c4f69dd2ee497bd077671dd409e706b0ef5b46573`. Odniesienie do T3 Code 3f4e5a218213c8885d9fe10f2c4478829385e5fc w packages/shared/src/keybindings.ts, apps/web/src/keybindings.test.ts, ChatComposer.tsx i TraitsPicker.tsx.
Test: na Studio `bun run e2e e2e/serve-effort-keys.e2e.ts e2e/serve-controls.e2e.ts --workers=1 --timeout=80000 -g "CMD-14|PKEY-07"` z podpisaną aplikacją, rzeczywistym CLI, osobnym HOME i lokalnym serwerem HTTP udającym dostawcę. Vitest dla keys, keys-rules i composer-views, typecheck oraz oxlint.
Wynik: 5/5 E2E w 56,1 s, 88/88 Vitest, typecheck i lint bez błędów. Log Studio `/tmp/ade-622-47a0/cmd559/run-69Pn/run.log`.

Mod+Shift+E otwiera istniejący wybór wysiłku. Na szerokości 580 px ustawia fokus na bieżącym poziomie we wspólnym menu. Ctrl+Shift+przecinek i Ctrl+Shift+kropka zmieniają poziom w obie strony i przechodzą przez granicę max/off bez otwierania menu, zmiany szkicu i wysłania tury. Test przypisuje też własne skróty do trzech nazw T3 w keybindings.json. Dodatkowe zdarzenia klawiatury odtwarzają wartości code i key z testu T3 dla AZERTY i Dvoraka, bez zmiany układu systemowego. Ctrl559 przed poprawką nie obsłużył KeyW ze znakiem < (run-1pRF/run.log). Po poprawce pełny przebieg na Rew559 przeszedł także dla tej kombinacji.

Polecenia /thinking i /effort obejmują siedem poziomów modelu testowego, źródła „settings” i „session only” w statusie, powrót przez auto oraz błąd z listą dozwolonych wartości. Test PKEY-07 sprawdza panel, strzałki, Tab dla Ultracode, anulowanie, zatwierdzenie przez s i Enter, treść kolejnego zapytania i brak zmian w pliku ustawień przy zmianie tylko dla sesji.
