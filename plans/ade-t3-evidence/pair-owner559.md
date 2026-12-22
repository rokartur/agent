# Parowanie z konsoli i okna

Wiersze: HOST-03

Data: 2026-12-22

Rewizja: Studio, podpisany Tracker559.app, SHA-256 pliku ade-tauri 8cc9e589f0db1c82c19c2c3bb8a8d47ab52cfa285b91f47802b18933853039bf.

Test: Playwright na CEF w osobnych katalogach domowych, client-access.e2e.ts 8/8 (host559/temp/pair1.log) i desktop-links.e2e.ts „a pairing link asks” 1/1 (pair2.log). trackerTests559.log 1173/1173, w tym cli_pairing_defaults_to_read_only_and_refuses_terminal_access, a_code_pairs_one_device_once, a_code_expires_after_five_minutes, a_client_unused_for_thirty_days_pairs_again i scopes_are_fixed_at_pairing_and_an_unknown_one_grants_nothing. Testy widoku QR i sposób tworzenia linków opisano również w client-access.md.

Wynik: Polecenie lokalnego właściciela `ade-tauri pair [--scope NAZWA] [--label ETYKIETA] [--address ADRES]` na Uniksie otwiera okno do potwierdzenia. Bez podanego zakresu proponuje tylko odczyt. Przy wyłączonym dostępie, SSH_CONNECTION, SSH_TTY, niezgłoszonym adresie i próbie wybrania terminala odmawia. Ten sam formularz co w ustawieniach generuje kod, QR i /pair#token dopiero po zgodzie. Wynik polecenia nie zawiera kodu. Anulowanie kolejnej propozycji nie tworzy drugiego biletu. Jednego kodu nie da się zużyć drugi raz. Zmiana zakresu wymaga ponownego parowania. Po 30 dniach bezczynności uprawnienie wygasa. Link agent://pair wymaga potwierdzenia. Na Windows dostępne jest parowanie w oknie, polecenie wymaga lokalnego gniazda Unix. Testy nie używały fizycznej kamery.
