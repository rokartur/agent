# Grok Build przez lokalny SDK

Wiersze: AGT-13, AGT-14

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA-256 ade-tauri w Market559.app `09682d86c27fb5188068496f66e3d9e78098849cb59626ae1b301c63c755e945`. SHA-256 ade-grok.mjs `a13df505dbc92cb403161059bd292db42bf1b4795f8bf69a9568b6b8f546a720`.

Test: na Studio `bun run e2e e2e/grok-build.e2e.ts --workers=1 --timeout=42000` z ade/web, `node --test ade-grok.test.mjs` z ade/tauri/src/providers/grok, `bun run typecheck` i oxlint zmienionych plików. W przebiegu grokTestsE559 zaliczono 930 testów Tauri i 316 ade-core, 5 pominięto. Testy korzystają z odizolowanych katalogów domowych i lokalnych modułów zgodnych z interfejsem SDK 1.5.5. Bez instalacji SDK, kont produkcyjnych, zewnętrznego OAuth i wywołań modelu.

Wynik: 6/6 testów okna, 1/1 test protokołu. Pierwszy build Switch559 zatrzymał się na nieaktualnej liście poleceń Tauri. Po ponownej kompilacji manifestu paczka zarejestrowała nową komendę. Settle559 ujawnił powtarzające się klucze React w panelach kont i historii. Po rozróżnieniu kluczy Market559 pokazał dokładnie jedno pole referencji, a odpowiedzi subagenta trafiły do transkryptu. Typy i lint przeszły.

- W ustawieniach test uruchomił procedury logowania i wylogowania SDK. Odrzucono surowy tekst klucza. Referencję do CURSOR_API_KEY przypisano tylko do wybranego konta. Zmiana poświadczeń zatrzymała właściwą sesję bez przerwania drugiej. Próba przełączenia trwającej sesji sprawdziła nieaktualne i nieistniejące konto przed zatrzymaniem, następnie zachowała historię po zmianie profilu.
- Wcześniejszy wątek ACP przekazał zapis rozmowy do Grok Build i do osobnej gałęzi. Test sprawdził strumień odpowiedzi, sterowanie w trakcie tury, blokadę niepotwierdzonego Full access i wznowienie z poprzedniego punktu kontrolnego. Cofnięcie do początku utworzyło nową sesję. ADE zachowuje ostatnie 128 odwołań do punktów kontrolnych. Starsze wpisy i wiadomości sterujące wewnątrz tury mogą wymagać przeniesienia kontekstu z transkryptu.
- W trybie Supervised dostępne są tylko narzędzia odczytu. Tryb Auto korzysta z klasyfikatora SDK. Test Node podstawił platformę win32 w procesie potomnym, potwierdził odrzucenie Auto-accept edits, przekazanie ustawień użytkownika i wtyczek oraz dołączenie ustawień projektu tylko dla Full access. Zweryfikował też przekazanie parametrów MCP oraz odczyt komunikatów zadania bez jego prywatnych argumentów. Próba nie obejmuje natywnego systemu Windows ani uruchomienia rzeczywistych serwerów MCP.
