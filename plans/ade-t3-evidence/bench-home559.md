# Osobne katalogi benchmarków

Wiersze: OPS-18
Data: 2026-12-22
Rewizja: Studio macOS ARM64, robocze kompilacje debug GPUI 6f90b6ef1bbae874dc2b7962bf8c6e8d199d8681406a08a29e58e7adc5572730 i VoiceKit559.app 279d40a21056aeca67db931cfb89d920dbffdffd5db6224099c51368f00f70ae.
Test: Kolejne uruchomienia GPUI z --bench-start, --bench-frames, --bench-streams, --bench-terminal, --bench-echo, --bench-rss, --bench-crew i --bench-attach. Tauri z --bench-start oraz bun bench/run.ts dla streams i terminal. Osobne HOME i TMPDIR, plik kontrolny w .agents/app/index.log. Logi Studio /tmp/ade-622-47a0/benchHomeG559 i benchHomeT559.
Wynik: 8/8 GPUI, 3/3 Tauri. W obu katalogach .agents pozostał wyłącznie niezmieniony plik kontrolny. Test benchmark_homes_are_distinct_and_leave_other_runs_alone sprawdził współistnienie dwóch magazynów i niezależne usuwanie.

GPUI obsłużył trzy strumienie zespołu i 8024 zdarzenia. Połączenie z prawdziwym agent serve trwało 1019,1 ms dla nowego procesu i 1,3 ms przy kolejnym podłączeniu. Tauri użył agenta testowego i pomiarów z przeglądarki. Start trwał 1128 ms, p95 klatki wyniosło 10,1 ms przy strumieniach i 10 ms w terminalu. Na tej samej paczce 3/3 scenariusze usageH559 połączyły się przez CDP. Wyniki służą do kontroli działania flag. Pomiar wydajności wersji release opisano w [osobnym raporcie](frames559.md).
