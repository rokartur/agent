# Odpowiedzi, wznowienia i limity webhooków Workflows

Wiersze: AUTO-10, AUTO-11

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Odniesienie T3 Code 3f4e5a2 docs/user/workflows.md. Studio macOS. Wstępne próby w Muse559c.app SHA-256 `46c3d83f72c7f95cab5563ae273d74bad5d7789ff8a49881b4ce84cd616aeb81`, wznowienie w ChildrenB559.app SHA-256 `deded452aa1264c26b00375aceb84d29879f03d4485e04b8532621f14168f6e3`.

Test: Playwright ade/web/e2e/automations.e2e.ts. W /tmp/ade-622-47a0/diff17/pj47.log przeszedł przypadek webhooka, po poprawieniu kolejności oczekiwania na odpowiedzi w próbie klawiatury zielony pj48.log. Warunek wznowienia potwierdzony w pj52.log po włączeniu obsługi session/resume w procesie testowym. W /tmp/ade-622-47a0/ownershipTests559.log przeszły m.in. a_daily_workflow_missed_by_more_than_ten_minutes_is_skipped_and_few_skips_are_kept, a_workflow_start_that_fails_is_retried_then_pauses_and_a_failed_turn_pauses_at_once i workflows_wait_while_labs_is_off_and_go_on_when_it_is_on.

Wynik: Labs pokazało domyślnie 500 pominiętych uruchomień, utrwaliło 10 000 i odrzuciło 10 001. Dwa lokalne procesy ACP zadały niezależne pytania. W Needs you J i K przenosiły wybór, L otwierało i zamykało powiązaną sesję. Cyfra 2 wskazała opcję, a Enter przekazał odpowiedź pierwszemu procesowi. Drugi proces został zatrzymany po potwierdzeniu, All runs zachowało oba wyniki. Po kontrolowanym błędzie agenta stan paused nie miał terminu automatycznego ponowienia. Resume doprowadziło do sukcesu pod tym samym identyfikatorem przebiegu i sesji. Oddzielny test Rust z przesuwanym zegarem potwierdził odstępy 5, 20, 80 minut po błędach uruchomienia.

Na adresie pętli zwrotnej dedykowanego profilu ustawiono webhook przypisany do definicji, z grupowaniem dostaw przez pięć minut. Pierwsze żądanie z treścią 1 MiB + 1 bajt otrzymało HTTP 413, następne o wielkości dokładnie 1 MiB HTTP 202. Po łącznie 60 przyjętych dostawach w minucie kolejna otrzymała HTTP 429. W czasie próby nie wystartowała żadna sesja.

Zakres obejmuje istniejący mechanizm skryptów Agent CLI. Ponowienia błędów startu nie potwierdzają checkpointów osobnych kroków TypeScript. Interfejs CLI i sygnały kanałów AUTO-11 nie zostały potwierdzone tą próbą.

Końcowy przebieg wszystkich siedmiu prób na Studio w podpisanej Auth559.app SHA-256 `f007835ac187e9d1a4af944a36b5a5ad5ee23044dc9ea9bbc7a497907c5bb34b` zakończony powodzeniem w 47,2 s (`/tmp/ade-622-47a0/diff17/pj53.log`). Definitions automatycznie wykrył zewnętrzną edycję, a dwie kolejne próby zapisu z nieaktualnego edytora pozostawiły zmiany drugiego autora na dysku. Wśród 1082 udanych testów Tauri w `authTests559.log` test `an_external_edit_after_scheduling_is_checked_again_before_launch` potwierdził ponowne sprawdzenie pliku po zaplanowaniu zadania przed wywołaniem agenta.
