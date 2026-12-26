# Odzyskiwanie wątku po limicie dostawcy

Wiersze: AGT-31, AGT-32

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, RecoveryApp559.app, SHA-256 pliku ade-tauri `217142ff92afebefc96dd34ffbeefee3687306b41b21f593e4714506fe4f22db`.

Test: `bun run e2e e2e/limit-recovery.e2e.ts e2e/providers.e2e.ts --workers=1 --timeout=34000` na izolowanym katalogu domowym z lokalnym symulatorem ACP. Dodatkowo `bun run test src/provider-detail.test.tsx src/providers.test.ts src/settings-search.test.ts src/settings-routes.test.ts` oraz testy Rust modułu providers/recovery.

Wynik: 8/8 E2E i 77/77 testów interfejsu. W oknie sprawdzono baner, termin resetu, wznowienie ręczne i automatyczne, wyciszenie, anulowanie, zatrzymanie i ochronę wiadomości po operacji ze skutkami ubocznymi. Bez terminu resetu interfejs zaplanował ponowienie za dwie minuty i anulował je po wyłączeniu ustawienia. Rust sprawdza odstępy 2, 5 i 15 minut, zakończenie po trzecim ponowieniu oraz dokładność wyciszenia w obrębie jednej sekundy. Próby z rzeczywistym upływem czasu dotyczyły krótkiego resetu symulatora. Harmonogram działa w uruchomionej aplikacji.

2026-12-26, #520: ponowienie, które czeka, jest zapisane w `limit-retries.json` i wraca po starcie aplikacji. W oknie na macOS przeszło 5/5 testów `ade/web/e2e/limit-recovery.e2e.ts`, z nowym „a retry that waits outlives a restart and goes once, after the reset; a cancelled one does not”: aplikacja zamknięta przed resetem wysłała wiadomość raz, po resecie, a trzecie uruchomienie nie wysłało jej ponownie.
