# Lokalny agent ACP i logowanie

Wiersze: AGT-26

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi, Studio, Auth559.app, SHA-256 ade-tauri `f007835ac187e9d1a4af944a36b5a5ad5ee23044dc9ea9bbc7a497907c5bb34b`.

Test: `bun run e2e e2e/acp-login.e2e.ts --workers=1 --timeout=42000` na Studio, log `cmd559/run-8QUN/run.log`. Test uruchamia lokalny adapter ACP w izolowanym katalogu.

Wynik: 4/4. Adapter zachował dosłowne argumenty i uzgodnił wersję 2, a przy odmowie ponowił żądanie z wersją 1. Przed otwarciem strony aplikacja pokazała tylko pochodzenie URL. Po odmowie wznowiła sesję nowym procesem z obiema wiadomościami. Formularz i backend odrzuciły wartość klucza zamiast odwołania. Polecenie logowania wykonało się w terminalu aplikacji. Test nie otwierał rzeczywistej strony logowania, nie korzystał z kont ani z zapisanych kluczy.
