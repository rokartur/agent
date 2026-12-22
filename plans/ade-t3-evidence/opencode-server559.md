# OpenCode przez serwer lokalny lub zewnętrzny

Wiersze: AGT-15, AGT-16

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA-256 ade-tauri w Open559.app `ff9802ec12c8ac152faa0fd1dc4d8c74967e1ceb42347ab094f24dcfc5d7cfcb`.

Test: Na Studio `bun run e2e e2e/opencode-server.e2e.ts --workers=1 --timeout=42000` z ADE_APP wskazującym na podpisaną aplikację, `node --test ade/tauri/src/providers/ade-opencode.test.mjs` i test Rust `providers::opencode::tests::opencode_external_requires_a_safe_url_and_ignores_local_credentials`.

Wynik: 3/3 E2E w 11 s, 2/2 Node, 1/1 Rust. Zewnętrzny adres nie otrzymał lokalnych poświadczeń. Odrzucono przekierowanie i hasło podane wprost, zmiana adresu wyczyściła odniesienie do hasła. W 2.3.1 potwierdzono wybór modelu projektu, reguły odczytu .env i .env.local, odmowę zgody, sterowanie w tle, zachowanie innych opcji przy wyłączeniu kompakcji w tle oraz /compact. W 1.14.19 sprawdzono wykrycie wersji mimo odpowiedzi HTML, zachowanie błędnej konfiguracji z komunikatem i ręczne podsumowanie. Aktualizacja zachowała główną wersję pakietu i restartowała tylko pasującą usługę lokalną.

Testy korzystały z tymczasowych katalogów i atrap HTTP, opencode oraz npm. Nie wykonywały rzeczywistych instalacji, płatnych zapytań ani logowania do kont.
