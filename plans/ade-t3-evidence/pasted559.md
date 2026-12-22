# Ochrona wklejanych kluczy

Wiersze: CHAT-35
Data: 2026-12-22
Rewizja: Mac Studio ARM64, Pasted559.app SHA-256 d3f83224e8b20269add464511a8e396d77dd5a2252175ec3c2feeef5d1e04ec6.
Test: e2e/transcript.e2e.ts z filtrem CHAT-35, testy pasted_keys, permissions, client_access::api, kontrola bindingów, frontend Vitest. Logi Studio w /tmp/ade-622-47a0/chat559/pastesafe559c/log, keybind559.log, pastedcheck559.log.
Wynik: 1/1 w oknie, 9/9 Rust i 2695/2695 Vitest. Test użył danych syntetycznych. Dwa klucze w oddzielnych liniach, w tym przypisanie nazwy, nie trafiły do tekstu szkicu. Publiczna zmienna VITE_ pozostała w tekście. Sprawdzono podgląd, zmianę nazwy, zapis obu wartości, zapis jednej, ostrzeżenie przed wklejeniem jawnym oraz skrót wklejenia jako tekst. Test skrótu zastąpił natywny schowek kontrolowanym zdarzeniem.

Rust sprawdził tryb 0600, usuwanie po 24 h, zachowanie innych plików i odmowę dla dowiązania katalogu. Zapis jest lokalny, dostępny wyłącznie w oknie obszaru roboczego na Unix. Aplikacja usuwa przeterminowane pliki przy starcie i co 15 minut działania. Gdy aplikacja jest zamknięta, pliki pozostają do kolejnego uruchomienia. Zdalny host i Windows zwracają odmowę. Karta request_secret i zmiana komputera pozostają osobnym otwartym kryterium.
