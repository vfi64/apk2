# Stand von apk2 v0.1.0 gegenüber Fassung 3

Abgleich am Commit `6226546bb27a2fc01f404d9a19244b6eec0e75e1` (main, 29.11.2026). Maßstab ist
[VERFASSUNG_FASSUNG_3.md](VERFASSUNG_FASSUNG_3.md). Diese Datei beschreibt Abweichungen; sie ändert die
Verfassung nicht. Die Belege beziehen sich auf den Ausgangsstand des Abgleichs.

## Kernaufrufe

| Fassung 3 | v0.1.0 | Beleg |
| --- | --- | --- |
| `resolve`: Wurzel, Identität, geprüfte Policy | Interne Auflösung prüft Wurzel, GitHub-Identität, Basis und Pfade. Eine Policy wird nicht geladen. | `src/gate.rs:69–113`, `src/main.rs:81–92` |
| `lock` mit WAIT/BLOCKED | Kein eigener Sperraufruf. Git prüft und setzt Referenzen in einer Transaktion. | `src/main.rs:81–92`, `src/repository.rs:146–170` |
| `gate`: Prüftabelle der Policy auf sauberer Kopie | Ein vom Aufrufer übergebener Prüfer läuft auf einer Kopie des Kandidatenbaums. | `src/main.rs:56–68`, `src/gate.rs:116–140` |
| `gate` stoppt bei verändertem Nutzer-Arbeitsbaum (ERROR) | Vergleicht vor dem Kandidatenbau und nach dem Prüferlauf `HEAD`, Refs außerhalb der Vorschlags-Refs, den echten Index und den Arbeitsbaum. Git meldet relevante Pfade, reguläre Dateien werden nach Inhalt und ignorierte Dateien nach Größe und Änderungszeit verglichen. Eine Abweichung ergibt `ERROR` ohne Veröffentlichung oder Reparatur. | `src/gate.rs:116–184`, `src/repository.rs:160`, `tests/rust_gate.rs:602–723` |
| `mutate`: Commit, Branch-Änderung, Push; gleicht Index der ausgewählten Pfade an | `propose` verwendet den geprüften Baum für den Commit und legt nur `refs/apk2/proposals/NAME` an. Der Quellbranch wird dabei verifiziert. Der echte Index bleibt unverändert. Ein Push ist nicht Teil des Aufrufs. | `src/proposal.rs:33–46,69–70,85–99`, `src/repository.rs:109–115,146–187`, `tests/rust_gate.rs:394–440` |

## Rückgabe und Prüfbeleg

| Fassung 3 | v0.1.0 | Beleg |
| --- | --- | --- |
| Sechs Zustände, Exit 0–5 | Vier Zustände mit Exit-Codes. PASS 0, REJECTED 1, ERROR 2 und BLOCKED 3. WAIT und UNKNOWN fehlen. | `src/gate.rs:23–28`, `src/main.rs:108–113` |
| JSON mit Zustand, Ergebnis und Begründung | JSON gibt `state`, `base` und `tree` aus, bei `propose` zusätzlich `commit` und `outcome`. Ausgegebene Diagnosen gehen an stderr. Bei Prüfer-Exit 1 gibt es keinen eigenen apk2-Begründungstext. | `src/main.rs:93–125`, `src/gate.rs:137–155`, `src/proposal.rs:41–46` |
| Prüfbeleg mit Policy-Hash, Gate-Definition, Laufzeiteingaben | Policy-Hash, Gate-Definition und Laufzeiteingaben sind im JSON-Beleg nicht enthalten. | `src/gate.rs:30–34`, `src/main.rs:114–125` |

## Prüfumgebung und Grenzen

| Fassung 3 | v0.1.0 | Beleg |
| --- | --- | --- |
| Ohne Zugangsdaten, ohne Tokens in der Umgebung | Die geerbte Umgebung wird geleert. `PATH` wird übernommen, `HOME` und `TMPDIR` zeigen auf ein temporäres Verzeichnis. Der Start des Prüfers isoliert den Zugriff auf Zugangsdaten des Hosts nicht. | `src/gate.rs:121–140`, `README.md:24–26,125–129` |
| Netz nur, wenn deklariert | Der Prüfer wird ohne Netzbeschränkung gestartet. | `src/gate.rs:127–140` |
| Hook, Erlaubnisliste, Adapter | Ein Hook, eine Erlaubnisliste und ein Agentenadapter fehlen. | `src/main.rs:1–14,81–92`, Dateibaum des Basis-Commits |
| Policy als TOML, unbekanntes Feld → BLOCKED | Die CLI lädt keine TOML-Policy. BLOCKED gilt unter anderem für ungültige CLI-Argumente. | `src/main.rs:16–78`, `src/gate.rs:69–113` |
| Test: keine Git-Mutation außerhalb von `mutate` | Kein Test erzwingt diese Quellcodegrenze. Die vorhandenen Tests prüfen das Verhalten der Release-CLI und lokale Git-Verträge. | `.github/workflows/contracts.yml:23–24,42–43`, `tests/` am Basis-Commit |

## Budgets

| Größe | Startwert | v0.1.0 | Durchgesetzt |
| --- | --- | --- | --- |
| Öffentliche Kommandos | ≤ 20 | 2 (`gate`, `propose`) | nein |
| Direkte Laufzeit-Abhängigkeiten | ≤ 5 | 0 | nein |
| Kern- und Gesamtcode | ≤ 3.000 / ≤ 10.000 Zeilen | 676 / 803 Zeilen | nein |

Gezählt sind alle Zeilen der versionierten Rust-Dateien unter `src/` einschließlich Leerzeilen und Kommentaren, beim Kern ohne den CLI-Einstieg `src/main.rs` und beim Gesamtcode mit ihm, jeweils ohne Tests.

Kein Gate erzwingt die Budgets (Fassung 3, Ziel 11 und Grenzregel „Größen-Gates“).

## Offene Entscheidungen aus Fassung 3

| Nr. | Stand | Beleg |
| --- | --- | --- |
| 3. Eigener Push | Vorerst lokale Vorschläge mit Übertragung durch den Owner. Eigener Push zurückgestellt (Owner, 26.11.2026). | `README.md:123–129`, `src/main.rs:81–92`, `src/proposal.rs:75–117` |
| 1, 2, 4 | Die konkrete Abnahmeentscheidung (1) und die Wahl einer technisch getrennten Agentenidentität (2) sind im Basisstand nicht belegt. Die Webseite belegt einen Pilot in einem weiteren Repo. Eine ausdrückliche Wahl als Testrepo für Schritt 3 (4) ist dort nicht dokumentiert. | `README.md:119–129`, `docs/index.html:36–45,156–160` |
