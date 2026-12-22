# Kiro V3 przez ACP

Wiersze: AGT-19, AGT-20

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA-256 ade-tauri w Images559.app `0f0205c206a12dca2eafb5cfa98bc351de1dadb603010bf18eab3d71d0b8e6a9`.

Test: `bun run e2e e2e/kiro-v3.e2e.ts --workers=1 --timeout=42000` na Studio, Rust `kiro_and_fx_say_whether_they_are_signed_in`, `models_come_from_codex_fx_and_kiro_as_they_list_them`, TypeScript i oxlint.

Wynik: 5/5 E2E w 13,3 s. Sprawdzono program z profilu, rozpoznanie logowania KIRO_API_KEY bez ujawnienia wartości, wybór modelu, poziomu rozumowania i użytkowego agenta z ~/.kiro/agents. Po zmianie agenta model wątku zachował pierwszeństwo. Test potwierdził jawne wyłączenie Autopilot na starcie także dla auto i accept-edits. Żądanie przeglądu zmian udostępniło jednorazową zgodę zamiast stałej. Po potwierdzeniu pełnego dostępu aplikacja zaakceptowała zgodę jednorazową, lecz przy braku tej opcji pozostawiła decyzję użytkownikowi. Sprawdzono kolejkę sterowania, natywne rozwidlenie do identyfikatora pierwszej wiadomości oraz kompakcję bez wysyłania tekstu /compact do modelu.

Użyto tymczasowego katalogu domowego i atrapy protokołu Kiro V3 2.27.1. Test sprawdził komunikaty RPC i IPC, bez płatnych zapytań lub rzeczywistych danych logowania.
