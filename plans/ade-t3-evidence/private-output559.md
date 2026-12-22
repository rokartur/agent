# Ochrona wyników poleceń i skryptów

Wiersze: PRV-12, PRV-13

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio, macOS ARM64. Testy używają wyłącznie sztucznych danych.

Test: Testy Rust `ipc::tests::private_replies_do_not_expose_secrets_in_alternate_fields` oraz `private_workflow_metadata_is_redacted_before_display` z binarnego zestawu mcptestC559. Test `workspace::job::tests::setup_masks_secrets_before_the_log_events_and_failure_tail` uruchamia skrypt w tymczasowym repozytorium.

Wynik: Oba testy IPC przeszły w `/tmp/ade-622-47a0/privateReply559.log`. Po serializacji odpowiedź nie zawierała testowego tokenu z tekstu, szkicu, pola kopiowania, ścieżki ani listy wyboru. Pozostało bezpieczne /help, odpadły polecenia z poufnymi argumentami i nieprawidłowe akcje panelu. Test skryptu przeszedł w `/tmp/ade-622-47a0/mcptestC559-core.log`. Log, zdarzenia i opis błędu nie zawierały tokenu ani treści wielowierszowego klucza. Zachowały następny wiersz, a błąd zawierał kod 17.
