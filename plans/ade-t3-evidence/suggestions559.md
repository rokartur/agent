# Podpowiedź następnego promptu

Wiersze: CHAT-08, CHAT-27
Data: 2026-12-22
Rewizja: 31d2733e ze zmianami roboczymi na Studio. Upload559.app SHA-256 `93f25828d7e4bf72edcf78468a11aeb662401696f9defed0884b473628106fc7`.
Test: na Studio `bun run e2e e2e/prompt-suggestion.e2e.ts e2e/composer-sources.e2e.ts --workers=1 --timeout=29000`, typecheck i oxlint. Testy Rust `sampling_requires_a_supported_server`, `predicted_text_cannot_arm_a_command_or_echo_automatic_messages`, `only_local_workspace_windows_can_call_the_registered_commands` oraz `bindings_match_the_rust_types`.
Wynik: 5/5 E2E w 25,1 s. Wskazane testy Rust, kontrola typów i lint przeszły. Powtórzenie CHAT-27 uwzględnia poprawkę dotyczącą ścieżek z tym samym początkiem.

Okno korzystało z rzeczywistych adapterów ADE połączonych przez standardowe wejście i wyjście z procesami testowymi. Nie uruchomiono usług chmurowych ani płatnego generowania. Testy sprawdziły protokół, interfejs i liczbę wywołań. Nie oceniały trafności odpowiedzi modelu.

- Codex zgłaszający wersję 0.165.0 dostał `thread/sample` z identyfikatorem zakończonej tury i wysiłkiem `low`. Wersja 0.164.9 nie dostała próby. Przewidywanie zawierające polecenie `/clear` nie trafiło do kompozytora.
- Klient ACP ogłosił `clientCapabilities.session.promptSuggestions` i odebrał opóźnione `prompt_suggestions_update` w formacie claude-agent-acp 0.115.1. Po starcie z wyłączoną funkcją nie reklamował tej możliwości.
- Dla obu protokołów podpowiedź była widoczna przy pustej wartości pola. Tab i strzałka w prawo wstawiły edytowalny tekst. Escape usunął podpowiedź. Liczba wywołań tury nie zmieniała się przy akceptacji. Procesy testowe nie otrzymały żadnego polecenia wykonania narzędzi.
- Wyłączenie funkcji w Settings → This device → Sessions pozwoliło kontynuować rozmowę bez ponownej inicjalizacji. Codex przestał otrzymywać próby. Okno pomijało dalsze wyniki Claude. Zgodnie z negocjacją możliwości ACP sam dostawca Claude stosuje zmianę po ponownym uruchomieniu sesji.
