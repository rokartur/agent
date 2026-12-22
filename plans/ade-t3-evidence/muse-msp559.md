# Muse Code w ADE

Wiersze: AGT-23, AGT-24

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA256 podpisanego Notes559.app/Contents/MacOS/ade-tauri to 79ed03a2f4a675498ee42bdfc38b65c6af9c35f5a59e72cd6f1a0d1cd3db3b70.

Test: W ade/web na Studio wykonano `bun run e2e e2e/muse-msp.e2e.ts --workers=1 --timeout=42000`. W Rust przeszły `providers::muse::tests::muse_only_uses_device_key_references` i `providers::catalog::tests::each_provider_runs_the_way_the_window_can_run_it`.

Wynik: 2/2 E2E. Osobny katalog domowy i lokalny proces symulujący protokół MSP. Wyłączony dostawca nie uruchomił się. Po włączeniu ADE pominął klucze z hosta i globalnych ustawień, odczytał listę modeli bez trybu zapisu i dodał własny model. Sprawdzono zmianę modelu w sesji, komunikat z muse login po błędzie autoryzacji i przygotowanie polecenia logowania. Test drugiej sesji potwierdził żądanie jednorazowej zgody, odmowę dla konkretnego etapu, odrzucenie Auto-accept edits, przełączenie na profil recenzenta Muse i pełny dostęp dopiero po potwierdzeniu. Po przywróceniu Supervised sesja ponownie żąda zgody. W obu trybach zachowano opcjonalną konfigurację serwera MCP. Opis dostawcy wskazuje brak cofania i trybu automatycznej akceptacji edycji.

Zakres: Testy sprawdzały kontrakt metody session/resume i wartości wysyłane do procesu Muse. Nie łączyły się z Meta ani rzeczywistym serwerem narzędzi. Nie uruchamiały interaktywnego logowania ani odczytu prawdziwego klucza. Działania wewnętrznego recenzenta i zewnętrznych narzędzi nie sprawdzano na prawdziwym koncie.
