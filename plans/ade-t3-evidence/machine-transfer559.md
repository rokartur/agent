# Przeniesienie rozmowy i plików między serwerami CLI

Wiersze: HOST-12, HOST-13, HOST-14

Data: 2026-12-22

Rewizja: `31d2733ed9420ec71cd3ef7e9a9b3bc56bea3ecf` ze zmianami roboczymi. Studio, macOS. Podpisana aplikacja Peers559.app, SHA-256 pliku ade-tauri `7f908a184883eaa0fba383e4231aad3f47a2987ad2fe3533457115a45e54673d`. CLI 0.1.142, SHA-256 `200ad95ef4d6f7e7cb39aace0bc94e6d1f6c457b142201a39c2b25fb45f05cdc`.

Test: `bunx playwright test e2e/environment-handoff.e2e.ts --timeout 80000` w ade/web, z ADE_APP i ADE_AGENT_CLI wskazującymi powyższe pliki. Osobno `bunx vitest run src/environment-handoff*test*`, `bunx tsc --noEmit` oraz oxlint dla trzech zmienionych plików E2E. W cli uruchomiono poniższe polecenia.

```sh
cargo test --locked --bin agent -- move_thread:: tools::tests::every_built_in_tool_states_its_facts
cargo test --locked --test acp -- serve::handoff::
cargo test --locked --bin agent -- interrupted_handoffs_do_not_publish a_pending_or_moved_session_cannot_restore_files
```

Wynik: CEF 10/10, Vitest 53/53, CLI odpowiednio 18/18, 3/3 i 2/2. Kontrola typów i lint bez błędów. W ade-core przeszedł też `move_proposals_are_live_local_and_never_accept_a_model_destination`. Logi na Studio w `/tmp/ade-622-47a0/host559/temp/` to host-final.log, host-vitest2.log, host2.log, host3.log i host-extra.log.

## HOST-12

Testy otwierają okno z menu sesji oraz palety poleceń. Model testowy wywołuje w prawdziwym CLI narzędzie RequestHandoff bez argumentów. Właściciel wybiera komputer i akceptuje zakres. Bezpośrednie potwierdzenie podczas pracy zwraca błąd zajętej sesji. W pierwszej próbie nowa wiadomość anuluje przeniesienie i zamyka kartę propozycji, rozmowa pozostaje u nadawcy, a plik pokwitowania nie powstaje. W drugiej próbie odbiorca dostaje również koniec odpowiedzi dopisany już po zgodzie. Testy CLI potwierdzają związanie biletu z połączeniem, odzyskanie pokwitowania po restarcie i brak ponownej wysyłki.

## HOST-13

W repozytorium testowym powstał nieopublikowany commit oraz różne treści tego samego pliku w indeksie i na dysku. Po wybraniu nieznanego projektu źródło pozostało bez pokwitowania. Przycisk „Add project and move” wymagał podania folderu. Po potwierdzeniu porównano HEAD, indeks, treść pliku i nowy plik w osobnym worktree odbiorcy. Okno otworzyło historię z nowego serwera. Testy CLI obejmują odłączony HEAD, gałęzie podagentów, wskaźniki Git LFS, rozbieżną gałąź oraz nowy plik większy niż 50 MiB. Przy przekroczonym limicie status i HEAD obu repozytoriów nie zmieniły się.

## HOST-14

W folderze „No project” odbiorca odczytał notes.txt o oczekiwanej treści. Nie otrzymał pliku .gitignore, pliku ignorowanego, .env ani node_modules. Źródło wyświetliło tryb tylko do odczytu i odnośnik do rozmowy u odbiorcy. CLI odmówił przy 10 001 wpisach, wielkości ponad 50 MiB, dowiązaniach, plikach specjalnych, zagnieżdżonych repozytoriach i kolizjach nazw. Próba z ograniczonym dostępem zachowała limit po restarcie. „Make it a normal thread” wymagało osobnego potwierdzenia przez uprawnionego użytkownika w zaufanym projekcie.

Próby przesyłają wyłącznie wygenerowane dane między dwoma izolowanymi katalogami domowymi na jednym Studio przez pętlę lokalną. Skrypt testowy zastępuje status i identyfikację Tailscale. Nie sprawdzano fizycznego połączenia dwóch komputerów ani pobierania danych LFS z serwera.
