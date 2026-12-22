# Wybór źródeł klonowania i publikacji

Wiersze: FORGE-03

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Odniesienie T3 Code 3f4e5a2, docs/user/source-control.md. Studio na macOS, OffersApp559.app. SHA-256 ade-tauri `bd5a4cd46e470498de9a6ae28396c40e1a0c5e007e06b55b28c958a4675d1acb`.

Test: Playwright ade/web/e2e/add-project.e2e.ts. Vitest forge-offers.test.ts, project-sources-model.test.ts oraz add-project.test.tsx. Rust rescan_reads_each_tools_sign_ins_and_says_what_to_do_for_the_rest. Logi Studio /tmp/ade-622-47a0/diff17/pr8.log, diff17/offers-unit.log oraz guidecheck559.log.

Wynik: 3/3 w oknie, 51/51 Vitest, wskazany test Rust przeszedł w serii 296/296.

1. Przy testowej zmiennej z tokenem API bez adresu e-mail widok ośmiu hostów wyświetlił wskazówkę i odsyłacz do zakresów. Sprawdzono osobne pola referencji dla Bitbucket Access token oraz Atlassian API token. Po zmianie preferencji, zapisie na dysk i Rescan w Add Project pojawił się Bitbucket.
2. Przy wyborze Forgejo, Bitbucket i wyłączonego GitLaba widoczne były pierwsze dwa źródła. Wpisanie octo/demo prowadziło do adresu bitbucket.org. Test podstawiał lokalne repozytorium i potwierdził zawartość sklonowanego README. Zewnętrzny transport był wyłączony.
3. Domyślna oferta zachowuje GitHub. W klonowaniu sprawdzono generowanie URL i odrzucanie niepoprawnych ścieżek. W publikacji lista uwzględnia włączone hosty obsługujące tworzenie zdalnego repozytorium w ADE, obecnie GitHub i GitLab. Nie testowano poświadczeń na rzeczywistym koncie Bitbucket ani tworzenia repozytoriów w serwisach.
