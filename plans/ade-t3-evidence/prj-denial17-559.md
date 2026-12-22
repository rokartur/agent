# Odmowa samodzielnej zgody na układ worktree

Wiersze: PRJ-17

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi na Studio. Uzupełnienie prj-layout17-559.md i testów okna z Open559.app (pj31.log 3/3).

Test: /tmp/ade-622-47a0/policyCTests559.log, 938 zaliczonych, 538 poza filtrem. client_access::backend::tests::mobile_and_mcp_agent_starts_cannot_approve_or_bypass_a_custom_layout oraz automations::session_host::tests::scheduled_new_threads_refuse_unapproved_layout_before_opening_a_session. W policyCTests559-core.log 323 zaliczone, 6 pominiętych, 129 poza filtrem.

Wynik: Żądania nowej sesji klienta mobilnego i agenta MCP przechodzą wspólną walidację, która odmówiła wykonania polecenia projektu bez zgody. Dodanie pola consent do żądania zwróciło błąd parametrów. Po zatwierdzeniu reguły mechanizm wybrał worktree, a zmiana polecenia (dopisana spacja) unieważniła zgodę i ponownie zablokowała start. Cofania samej zgody nie sprawdzano. Ścieżka używana przez harmonogram zwróciła odmowę przed otwarciem sesji, a projekt w trybie lokalnym i sesja bez projektu nie wymagały uruchomienia reguły. Plik kontrolny nie powstał. Testy obejmują rzeczywiste funkcje obsługi i walidacji na hoście. Nie podłączano telefonu ani zdalnego serwera.
