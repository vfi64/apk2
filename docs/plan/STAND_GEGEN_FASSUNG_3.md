# Stand von apk2 v0.2.0 gegenüber Fassung 3

Abgleich-Commit [Head des S3-Arbeitsbranches](https://github.com/vfi64/apk2/tree/codex/s3-productive).
Der genaue SHA steht in der S3-PR-Beschreibung. Vergleichsbasis ist `4dc2ec45288aa140b58550035be3aee031dbffe1`.
Der ursprüngliche Abgleich bezog sich auf `6226546bb27a2fc01f404d9a19244b6eec0e75e1`.
Maßstab ist [VERFASSUNG_FASSUNG_3.md](VERFASSUNG_FASSUNG_3.md).

## Kern und Entscheidungen

| Fassung 3 | Stand | Beleg |
| --- | --- | --- |
| `resolve` prüft Wurzel, Identität und Policy | Wurzel und Identität werden gegen Git geprüft. Policy-Modus, Task und Hook beziehen die Policy aus einem Commit. Schema und Felder werden geprüft. | `src/gate.rs`, `src/policy.rs`, `tests/rust_policy.rs` |
| `gate` prüft den Kandidatenbaum | Checks laufen in Dateireihenfolge in der Kandidatenkopie. Der Beleg nennt Policy-Blob-ID und Check-Exits. Eine Auswahl geschützter Pfade verlangt einen eigenen Vorschlag. | `src/gate.rs`, `tests/rust_policy.rs` |
| `gate` stoppt bei geändertem Nutzer-Checkout | Vorher-nachher-Vergleich von HEAD, Refs, Index und beobachtbaren Dateien. Die Vorschlags- und Remote-Tracking-Refs sind ausgenommen. | `src/repository/`, `tests/rust_gate.rs`, `tests/rust_policy.rs` |
| `mutate` verwendet den geprüften Baum | `propose` erzeugt Commit-Objekt und Vorschlags-Ref. Die Quell-Ref wird bei der Veröffentlichung verifiziert. Die Übertragung erfolgt mit Git und der Merge liegt beim Owner. | `src/proposal.rs`, `src/repository/`, `README.md` |
| `lock`, WAIT, UNKNOWN und Wiederanlauf | Die atomare Ref-Transaktion deckt die lokale Veröffentlichung ab. Eine separate Sperre, WAIT, UNKNOWN und ein Journal sind für diesen Slice zurückgestellt. | `src/proposal.rs`, `src/repository/` |

## Prüfbeleg, Gedächtnis und Grenzen

| Fassung 3 | Stand | Beleg |
| --- | --- | --- |
| Prüfbeleg und Laufzeiteingaben | JSON enthält Zustand, Basis, Baum, Policy-Blob und Check-Ergebnisse. Der Vorschlagsbeleg ergänzt Commit und Ergebnis. Ein separater Nachweis über Toolchain oder Laufzeit bleibt offen. | `src/main.rs`, `src/gate.rs` |
| Aufgabennotiz und Wiedereinstieg | `task` prüft, projiziert und aktualisiert die Notiz. Die Ansicht zeigt Quellen und berücksichtigt den akzeptierten Ref. Der Abschnitt `apk2 state` leitet Vorschlagszustand und nächste Aktion aus lokalen Git-Refs ab. Der Pakettest belegt denselben nächsten Schritt im frischen Klon. | `src/task_note/`, `tests/rust_task_note.rs`, `tests/test_install_flow.py` |
| Initialisierung und Agentenadapter | `init` erzeugt die Arbeitsdateien bei Bedarf. Der Claude-Hook prüft Bash-Kommandos gegen die Policy in `HEAD`. Er schützt gegen Versehen. GitHub setzt die Berechtigungen durch. | `src/init.rs`, `src/hook.rs`, `tests/rust_policy.rs` |
| Prüfumgebung | Geerbte Variablen werden geleert, PATH wird übernommen, HOME und TMPDIR liegen temporär. Prozessisolation und Netzsperre sind zurückgestellt. | `src/gate.rs`, `README.md` |
| Mutationsgrenze | Ein Budgettest prüft, dass die festgelegten Git-Mutationsliterale in `src/repository/` bleiben. | `tests/test_budgets.py` |

## Budgets

| Größe | Limit | Basis | S3 | Gate |
| --- | --- | --- | --- | --- |
| Öffentliche Kommandos | ≤ 20 | 5 | 7 | `tests/test_budgets.py` |
| Direkte Abhängigkeiten | ≤ 5 | 0 | 3 | `tests/test_budgets.py` |
| Kern- und Gesamtcode | ≤ 5.000 (Ausnahme, siehe [`BUDGET_AUSNAHMEN.md`](BUDGET_AUSNAHMEN.md)) / ≤ 10.000 Zeilen, je Datei ≤ 500 | 1.773 / 1.906 | 2.447 / 2.628 | `tests/test_budgets.py` |

Gezählt sind alle Zeilen der versionierten Rust-Dateien unter `src/` einschließlich Leerzeilen und Kommentaren, beim Kern ohne den CLI-Einstieg `src/main.rs` und beim Gesamtcode mit ihm, jeweils ohne Tests.
