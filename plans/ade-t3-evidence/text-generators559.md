# Generatory tekstu i zadania w tle

Wiersze: AGT-33, AGT-34

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. Generators559.app, SHA-256 1cf0cf593aa6d642ce436c2043d7fe2200890adef0bc82cfb50049b5aa242572.

Test: `bun run e2e e2e/text-generators.e2e.ts --workers=1 --timeout=42000`, `bun run typecheck`, Vitest dla ustawień, mowy i panelu sesji. Test Rust `generator_secrets_are_bound_to_the_saved_base_and_choices_fall_back` w genTests559.log.

Wynik: E2E 2/2 w 9,8 s, TypeScript bez błędów, Vitest 72/72. Na lokalnym serwerze HTTP pod 127.0.0.1 sprawdzono formularz Custom, Test i Show models, izolację instrukcji tytułu projektu, zapis tytułu, przygotowanie opisu zmiany z lokalnego repozytorium i korektę transkrypcji. Osobny wybór dla VCS nie zmienił generatora głosu. Usunięcie modelu głosu przywróciło domyślny. Po jego wyłączeniu wywołanie zostało odrzucone. Przewodniki PR nadal obsługuje osobna ścieżka forge/guide.rs z listą dozwolonych agentów kodujących.

Fikcyjny curl potwierdził protokoły OpenAI, OpenRouter i Anthropic bez wywoływania zewnętrznych usług. Test Rust objął blokadę polityką, odrzucenie klucza po podmianie adresu i przechowywanie klucza tymczasowego wyłącznie w pamięci. Trwałe ustawienie może zawierać referencję keychain: albo op://. Bez odczytów rzeczywistych sekretów, usług komercyjnych ani przeglądu rozliczeń.
