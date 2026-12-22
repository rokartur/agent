# Eksport OTLP z lokalnym odbiornikiem

Wiersze: OPS-09
Data: 2026-12-22
Rewizja: Studio macOS ARM64, Images559.app, SHA-256 ade-tauri 0f0205c206a12dca2eafb5cfa98bc351de1dadb603010bf18eab3d71d0b8e6a9. Formularz eksportu sprawdzono też w Policy559.app.
Test: bun run e2e e2e/diagnostics.e2e.ts -g 'OPS-09 explicit|the export form|the trace, feedback|Settings → Diagnostics says'. Dzienniki Studio /tmp/ade-622-47a0/chat559/importOTLP559/log i chat559/diagA559/log oraz diagTests559.log.
Wynik: 1/1 i 3/3 E2E, 948/948 w wybranych modułach Tauri. Odbiornik HTTP na 127.0.0.1 odebrał eksport próbny, a po restarcie także dane ze śladów. Agent trace summary --since 30m --limit 1 znalazł zapisane zdarzenia.

Adres w ustawieniach nie otrzymuje nagłówków ze środowiska. Zmienne AGENT_OTLP mają pierwszeństwo. Aby nie wysyłać danych Agenta do cudzego odbiornika, zgodność z T3CODE_OTLP_{TRACES,METRICS,LOGS}_URL wymaga jawnego AGENT_USE_T3_OTLP=true. Przy tym ustawieniu test potwierdził pierwszeństwo importowanego adresu przed OTEL_EXPORTER_OTLP_TRACES_ENDPOINT i brak nagłówków innego odbiornika. Polityka wersji 1 odrzuca observability. Starsza polityka może wyłączyć sygnał, ale nie może wymusić adresu. Eksporter używa HTTP/JSON. Nie wysyłano danych do usług zewnętrznych.
