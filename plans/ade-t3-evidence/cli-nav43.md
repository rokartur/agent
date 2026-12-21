# Integracja edytora z CLI na Studio

## CLI-11

Wiersz: CLI-11

Data: 2026-12-21

Rewizja: lokalne HEAD `b15bd059ec9014ce29444efd0ff2683bb237dc09` ze zmianami roboczymi. Na Studio użyto gotowego pliku z kopii roboczej `ade-t3-6517.S7fUck/src`.

Wersja: agent 0.1.142, debug, macOS 27.3 arm64

SHA-256: `16a3bff07e8cb419d190740b2ea5d9a98379cfb2703562d7556581d6658dd554` (plik wykonywalny CLI przed i po próbie)

Test: [cli-nav43.py](cli-nav43.py) z klasą Terminal z [cli-pty.py](cli-pty.py). Test korzysta z osobnych procesów CLI i tymczasowego HOME. Nie wymaga konta.

Kroki: z katalogu repozytorium wysłać skrypt na stdin Pythona w prywatnym katalogu obok kopii źródeł `src` na Studio. Skrypt tworzy i usuwa osobny katalog domowy.

```sh
ssh studio 'cd /tmp/ade-t3-6517.S7fUck/nav43-cli && python3 -B -' < plans/ade-t3-evidence/cli-nav43.py
```

Wynik: obie odpowiedzi JSON-RPC na `initialize` miały identyfikator żądania. Klient bez obsługi logowania terminalowego dostał pustą listę metod. Klient z obsługą terminala otrzymał metodę `terminal` z argumentem `--login`. Uruchomienie `agent acp` w PTY z tym argumentem wyświetliło „Account (subscription)”. Escape i `/quit` zakończyły proces z kodem 0 bez utworzenia pliku kont. Wiadomość, `-p`, `--json`, `--headless`, `-c` i `-r` osobno dały kod 2, pusty stdout i komunikat walidacji na stderr.

Dalszy przebieg sesji edytora dokumentują [testy ACP](cli-contracts.md#cli-11). Zakres CLI-11 obejmuje wejście edytora do Agenta przez ACP. Import sesji w ustawieniach okna pozostaje w ACP-02, a łączenie przez MCP i OAuth w EXT-01 i EXT-02. Tych scenariuszy okna tutaj nie sprawdzano.

## Dodatkowe próby diagnostyczne

Przy pustym HOME `agent doctor` podał „No saved account. Use /login.”, a `agent doctor --oops` podał składnię z `--provider`. Oba procesy zakończyły się z kodem 1. [Próby z kontami syntetycznymi](cli-contracts.md#cli-09) obejmują filtry, zliczanie błędów i limity. Do potwierdzenia pozostaje ścieżka w ustawieniach okna dla CLI-09 i naprawa bazy w OPS-06.
