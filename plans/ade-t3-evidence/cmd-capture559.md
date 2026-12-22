# Wybór źródła obrazu, nagranie i uprawnienia

Wiersze: VOX-19, VOX-20, VOX-21
Data: 2026-12-22
Rewizja: ADE 0.1.138, Studio macOS ARM64, SHA-256 RecoveryApp559.app `217142ff92afebefc96dd34ffbeefee3687306b41b21f593e4714506fe4f22db`.
Test: W ade/web uruchomiono `bunx playwright test e2e/window-snapshot.e2e.ts`, w ade/tauri sprawdzono testy media w speechcheck559.log.
Wynik: 11/11 E2E i 593/593 wybrane testy Rust. Są to rozszerzenia Agenta dotyczące wyboru źródła i nagrywania. Odrębny SnapShot T3 Code pozostaje w VOX-12–15.

- Listowanie okien oraz urządzeń iOS i Android nie przechwyciło obrazu. Testy z podstawionymi narzędziami sprawdziły dołączenie obrazu i filmu z wybranego źródła, raportowanie zniknięcia okna i odłączenia urządzenia, anulowanie, ponowny start, błąd drugiego startu i pobranie nagrania tylko raz. Test `a_recording_is_stopped_and_collected_once` sprawdza wartość 180 s. `a_recording_the_page_does_not_stop_is_ended_for_it` używa limitu skróconego do dwóch sekund.
- Testowe otwieranie ustawień odnotowało właściwe adresy dla ScreenCapture, Accessibility, Microphone i SpeechRecognition. W media.rs sprawdzono odczyt przez CGPreflightScreenCaptureAccess i AXIsProcessTrusted oraz odmowę otwarcia panelu poza macOS. Nie zmieniano uprawnień użytkownika. Nie uruchamiano innych systemów ani fizycznych urządzeń.
