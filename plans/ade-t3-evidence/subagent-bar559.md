# Aktywni subagenci i oś czasu

Wiersze: AUTO-02, AUTO-03

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Studio macOS, Muse559c.app SHA-256 ade-tauri `46c3d83f72c7f95cab5563ae273d74bad5d7789ff8a49881b4ce84cd616aeb81`. Odniesienie T3 Code 3f4e5a2, docs/user/subagents.md, ThreadSubagentsPanel.tsx i domyślne proactivePanelsEnabled w settings.ts. Osi czasu w Overview z GPUI odpowiada karta Subagents w prawym panelu ADE.

Test: Playwright ade/web/e2e/native-subagents.e2e.ts 2/2 w 6,3 s w /tmp/ade-622-47a0/diff17/pj46.log, typy w tcAUTOb.log. Test Rust forge::watch::tests::an_archived_settled_or_moved_session_is_revoked w /tmp/ade-622-47a0/ownershipTests559.log.

Wynik: W obu uruchomieniach proces testowy ACP wysłał przez stdio po cztery zdarzenia Agent i cztery kroki przypisane przez parentToolUseId. Pasek pokazał trzy trwające zadania, Show more rozwinął czwarty wpis, a Show less przywrócił trzy. Domyślnie panel pozostawał zamknięty. Po włączeniu opcji w Labs panel otworzył krok czwartego subagenta bez kliknięcia. W obu wariantach kliknięcie karty drugiego recenzenta po zamknięciu panelu rozwinęło jego kroki. Oś czasu nie zawierała pola edycji. Zgoda na czynność drugiego recenzenta trafiła do rodzica z nazwą subagenta. Proces otrzymał dokładnie jedną odpowiedź odmowną. Zakończenie operacji usunęło pasek i nie otworzyło ponownie panelu. Test Rust potwierdził odrzucenie obserwacji PR przez wątek z rodzicem w regule wspólnej dla startu i wznawiania. Test nie używał płatnego API ani rzeczywistego PR.
