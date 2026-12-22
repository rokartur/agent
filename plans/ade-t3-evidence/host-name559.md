# Nazwa własna, alias i wybór trasy

Wiersze: HOST-05
Data: 2026-12-22
Rewizja: 31d2733e ze zmianami roboczymi, macOS ARM64 na Studio. SHA-256 Hostnames559.app 8e847aa13b4c07f04e13ff50b15e150821b93e36b914bc7475e45273ae88c1fe.
Test: `bun run e2e e2e/linked-hosts.e2e.ts -g HOST-05` i `cargo test -p ade-tauri --bin ade-tauri --locked` z filtrem linked_hosts:: w zestawie. Dzienniki Studio w `/tmp/ade-622-47a0/chat559/nameA559/log` i `ownerTests559.log`.
Wynik: 1/1 w dwóch oknach na osobnych profilach. Zestaw Rust 1089/1089, w tym 4 próby wyboru trasy i test walidacji nazwy. Sprawdzono wolną, niedostępną oraz preferowaną trasę, a także komunikaty, gdy żadna nie odpowiada.

Polecenie `ade-tauri environment name "Rendering"` zadziałało przed uruchomieniem okna. Bez argumentu zwróciło zapisaną nazwę. Dodanie drugiej trasy w oknie połączyło localhost i 127.0.0.1 z tym samym hostem. Po zmianie nazwy w działającym procesie i po `--reset` drugi profil na następnym sprawdzeniu tras odczytał nazwę gospodarza i zachował alias Studio oraz ikonę serwera. Starszy host może nie podawać nazwy przy sprawdzeniu. Wtedy pozostaje ostatnia znana nazwa. To próba lokalna bez sieci między dwoma urządzeniami.
