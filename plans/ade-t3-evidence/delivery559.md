# Kolejność wiadomości w trakcie tury

Wiersz: SES-11

Data: 2026-12-22

Rewizja: Studio, macOS ARM64. Tracker559.app SHA-256 `8cc9e589f0db1c82c19c2c3bb8a8d47ab52cfa285b91f47802b18933853039bf`, agent 0.1.142 SHA-256 `322323b8dfc4f7aed813e9876be3e3936574c7a7a4201e4da19216489118732c`.

Test: `bun run e2e e2e/serve.e2e.ts e2e/serve-controls.e2e.ts -g 'SES-11|goal accepts a new|Steer joins'`. Dziennik na Studio w `/tmp/ade-622-47a0/chat559/ses11live559/log`.

Wynik: 4/4 w 39,5 s. W prawdziwej sesji CLI ze sterowanym modelem odpowiedź na steer pojawiła się po narzędziu, a zdarzenie steered pomiędzy początkiem a końcem pierwszej tury. Kolejka rozpoczęła drugą turę. Puste pole, próba ominięcia kolejki i wysłanie po zakończeniu zwróciły oczekiwane komunikaty. Późne wysłanie nie wywołało modelu i zachowało szkic. Panel /context poczekał na zakończenie kolejki. Zmiana celu, pauza, wznowienie i zatrzymanie przez /goal zadziałały w trakcie tury.
