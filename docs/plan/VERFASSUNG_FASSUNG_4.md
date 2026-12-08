<!-- Quelle: Fassung 3 (VERFASSUNG_FASSUNG_3.md, unverändert) mit den Owner-Entscheidungen vom 08.12.2026: Schichtenregel als Architekturgrenze, Rangfolge der Ziele, getrennte Budgets für Kern und Erweiterungen. Änderungen nur als neue Fassung. -->

# apk2 – Verfassung und Kern-Spezifikation (Fassung 4)

Dec 8, 2026 · @Volker Fickert

apk2 soll zeigen, dass ein sehr kleiner Kern den entscheidenden Schutz des Agentic Project Kit (Kit 1) für langfristige LLM-gestützte Entwicklung bietet, mit deutlich weniger Verwaltung und Kontext. Bevor der Kern entsteht, wird nachgewiesen, dass ein frischer Agent reale Arbeit richtig fortsetzt und der Owner auf GitHub tatsächlich allein über Merge, Regeln und Veröffentlichung entscheidet. Fassung 3 arbeitete das Review von Codex vom 10.11.2026 ein und legte die Sprache fest: Rust. Fassung 4 macht den Mikrokern zur Architekturgrenze: Der Code ist in Kern und Erweiterungen geschichtet, die Schichten werden im Code erzwungen.

Ziele, Nicht-Ziele, Zielkonflikte und Garantien bilden die Verfassung. Alles ab „Prüfgegenstand“ sind Arbeitshypothesen; sie ändern sich ohne Verfassungsänderung. Fassung 2 vom 9.11.2026 und Fassung 3 bleiben unverändert, weil Reviews und Tests auf sie verweisen.

## Ziele

apk2 macht langfristige Entwicklung mit LLM-Agenten nachvollziehbar und durch einen Menschen steuerbar, bei minimalem Kontext und Verwaltungsaufwand.

1. **Deterministischer Rahmen:** Das LLM bleibt wahrscheinlichkeitsbasiert. Deterministisch sind Zustandsübergänge, Prüfungen und Belege.
2. **Kein LLM für Berechenbares:** Was sich deterministisch berechnen lässt, läuft lokal als Code und nie durch ein LLM.
3. **Gedächtnis im Repo:** Git trägt Projektquellen und akzeptierte Entscheidungen. Eingecheckt wird jede maßgebliche Eingabe, auch eine erzeugte wie eine Abhängigkeitssperrdatei. Reine Ansichten werden nicht eingecheckt.
4. **Minimaler Kontext:** Der Agent liest pro Aufgabe eine kleine, deterministisch erzeugte Ansicht mit Quellenangaben, nie das ganze Gedächtnis.
5. **Menschliche Steuerung:** Merge, Release und Änderung verbindlicher Regeln entscheidet nur der Owner. Diese Zusage gilt erst, wenn sie auf dem tatsächlichen Zielsystem nachgewiesen ist.
6. **Sicherheitsgrenze:** Alles, was ein LLM liefert oder liest, und jeder Projektcode, den eine Prüfung ausführt, gilt als nicht vertrauenswürdig. Es gelten minimale Rechte.
7. **Unabhängige Prüfung:** Wer schreibt, prüft nicht sich selbst. Geprüft wird genau der Inhalt, der integriert werden soll.
8. **Wiederanlauf:** Jede mutierende Operation hat Vor- und Nachbedingung. Ist die Wirkung unklar, bleibt sie offen und wird nicht geraten.
9. **Unabhängigkeit von Agent und Modell:** Der Kern kennt weder Claude Code noch Codex. Dünne Adapter binden sie an.
10. **Mikrokern:** Wenige Kernaufrufe liefern Mechanismen. Policy steht deklarativ in der Repo-Konfiguration. Der Code ist in einen Kern und Erweiterungen geschichtet. Erweiterungen bauen auf dem Kern auf, der Kern nie auf einer Erweiterung. Das wird im Code erzwungen.
11. **Begrenzte Größe:** Obergrenzen stehen vor dem Bau fest und werden per Gate erzwungen. Gezählt wird auch, was der Owner im Alltag bezahlt.
12. **Erfolg außerhalb des Kits:** Bei jeder Aufgabe ist erkennbar, was das Zielprojekt gewonnen hat und wie viel Kit-Arbeit dafür anfiel. Zuerst Comm-SCI.
13. **Beenden ist ein Ergebnis:** Genügen Standardwerkzeuge, endet apk2 nach Schritt 1 oder nach dem Pilot. Das zählt als Erfolg.
14. **Forschung als Hypothese:** Jede übernommene Idee ist austauschbar und wird am eigenen Repo gemessen.

## Nicht-Ziele

apk2 enthält bewusst nicht, was Standardwerkzeuge liefern oder was Kit 1 teuer gemacht hat.

- **Kein eigener Git-Workflow ohne belegte Lücke:** Kernteile entstehen nur für einen Verlust, den Schritt 1 am Standardablauf beobachtet hat.
- **Kein eigener Transport:** keine Browser-Steuerung, keine Work-Order-Dateien, kein Cockpit als Voraussetzung. Der Agent arbeitet direkt im Repo.
- **Keine GUI** im Kern oder als Pflichtbestandteil.
- **Kein Serverprozess am Anfang:** ein ausführbares Programm mit lokalen Modulen. Ein Server erst mit konkretem Grund.
- **Kein Selbst-Hosting am Anfang:** apk2 wird mit dem Standard-Stack entwickelt und erprobt in einem anderen Repo.
- **Keine eingecheckten Ansichten:** keine Handoff-Pakete, Statusdateien oder generierten Seiten im Repo und keine Commits, die nur solche Ansichten fortschreiben.
- **Keine Commit-Bindung von Zustand:** Frische wird am Inhalt geprüft, nicht an Commit-Kennungen.
- **Kein Multi-User-Betrieb:** Zielnutzer ist eine Person mit mehreren Repos.
- **Keine LLM-Zusammenfassung als Autorität** für Gates, Releases oder Belege.
- **Keine eigene PR-Bereitschaftsanzeige im Pilot:** Das zeigt GitHub selbst (vgl. KIT-GF-102).
- **Keine Rückwärtskompatibilität zu Kit 1** außer einem dokumentierten und erprobten Umzugsweg mit Rückweg.

## Aufgelöste Zielkonflikte

Vier Ziele widersprechen sich paarweise; die Auflösung ist hier festgeschrieben. Die Belege stammen aus dem Selbst-Hosting von Kit 1. Für Comm-SCI wird die tatsächlich eingesetzte Kit-1-Konfiguration im Pilot gesondert gemessen.

| Konflikt | Auflösung | Beleg aus Kit 1 (Selbst-Hosting) |
| --- | --- | --- |
| Gedächtnis im Repo gegen minimalen Kontext | Das Repo speichert alles Maßgebliche. Gelesen wird eine kleine Ansicht je Aufgabe; Quellen nur bei Detailfragen. | Neun Pflichtlektüren 871.866 Byte, rund 218.000 geschätzte Token; Kontextpakete je rund 3.500 bis 3.800. Geschätzt, nicht gemessen verbraucht. |
| Gedächtnis im Repo gegen Verwaltungsaufwand | Nur maßgebliche Eingaben einchecken. Ansichten bei Bedarf erzeugen und am Inhalt prüfen. | 198 Handoff-Refresh-Betreffzeilen vom 1.10. bis 4.11.2026 (Baseline); laut Codex 204 am Stand 54e5e347. |
| Lokal gegen LLM-Nutzung | „Lokal“ heißt: alles Deterministische läuft als Code auf dem Rechner. Das LLM bekommt nur, was Urteil braucht. | 275 Kommandos, davon 131 diagnostisch. |
| Determinismus gegen Token-Sparen | Gespart wird am Lesen, nie an Prüfungen. Kein Gate wird aus Kostengründen beratend. | bestehende Regel im Plan context-budgeted-handoff-projections |

Aus diesen Zahlen folgt keine gemessene Ersparnis pro Sitzung. Sie zeigen nur, wo Kit 1 seinen Aufwand hatte.

**Rangfolge (Fassung 4):** Menschliche Steuerung, Sicherheitsgrenze und unabhängige Prüfung (Ziele 5–7) gehen der Schichtenregel vor. Die Schichtenregel geht Funktionen und Budgets vor. Eine Funktion, die sich nur unter Verletzung der Schichten bauen ließe, wird zurückgestellt oder anders geschnitten.

## Garantien und Entscheidungsgewalt

Jede Garantie nennt ihr Zielsystem und gilt erst, wenn Schritt 2 sie dort mit einem erfolgreichen und einem zuverlässig stoppenden Fall belegt hat. Die harte Grenze liegt bei GitHub, und nur dann, wenn der Agent keine Owner-Zugangsdaten erreicht.

| Ebene | Was sie garantiert | Was sie nicht garantiert |
| --- | --- | --- |
| Lokaler Hook | verhindert versehentliche Regelverstöße bei unterstützten Agenten | nichts gegen Umgehung per Subprozess, Alias oder anderes Werkzeug |
| Kern | prüft die Operationen, die über ihn laufen | nichts über Operationen, die an ihm vorbeigehen |
| Agentenumgebung | Der Agent handelt mit eigener, begrenzter Identität. | nichts, wenn er im Benutzerkonto des Owners läuft und dessen SSH-Schlüssel, `gh`-Anmeldung oder Credential-Helper erreicht |
| GitHub-Regeln am Zielrepo | Merge, Regeländerung und Veröffentlichung bleiben dem Owner vorbehalten, sofern im Testrepo belegt | nichts über einen bereits erfolgten Push auf einen Arbeitsbranch; eine spätere Merge-Prüfung verhindert die Übertragung nicht |

Daraus folgen sechs Regeln:

1. **Agentenumgebung ohne Owner-Zugangsdaten:** Ein lokal im Owner-Konto laufender Agent handelt faktisch als Owner, egal welche Regelsätze gelten. Trennung gibt es erst mit eigener Umgebung: Cloud-Agent mit eigener Identität, eigener macOS-Benutzer oder Container. Diese Regel ist eine Ergänzung von Claude; die Reviews nennen sie nur für die Prüfumgebung.
2. **Eigene Identität, nachgewiesen:** Ein feingranulares Token des Owners handelt in dessen Identität und scheidet aus. Eine GitHub App hat eine eigene Identität und kurzlebige Tokens. Auch dort ist `Contents: write` für den Merge-Endpunkt und für Releases relevant. Ob Regelsätze das abfangen, zeigt erst der Test.
3. **Geprüft werden die tatsächlich genutzten Zugänge:** Codex mit seiner GitHub-Anbindung, Claude Code lokal und in der Cloud. Jeder bekommt im Testrepo dieselben Versuche: Branch pushen, PR öffnen, mergen, Regel ändern, Tag und Release anlegen.
4. **Release-Zugangsdaten außer Reichweite:** PyPI- und Zenodo-Token liegen nur beim Owner oder in einer geschützten CI-Umgebung. Code aus einem PR erhält weder Owner- noch Release-Zugangsdaten.
5. **Vertrauenswürdige Pflichtprüfung:** Die Prüfung kommt aus einer Definition, die nicht im PR steht, und ihr Status wird nur von einer festgelegten Quelle akzeptiert. Freigegebene Abnahmetests gelten auch, wenn der PR eigene Tests mitbringt. Eine Änderung am verbindlichen Prüfer braucht eine Freigaberegel, die schon vor dem PR bestand.
6. **Fachliche Absicht beurteilt der Owner:** Grüne Prüfungen belegen Regeltreue, nicht, dass die Tests die Absicht abdecken.

Trägt das Zielrepo diese Trennung nicht, bereitet der Agent lokal vor und der Owner überträgt den Vorschlag. Dann braucht apk2 keinen eigenen Push. Dateien im Arbeitsverzeichnis bearbeitet der Agent frei; kontrolliert wird, was in die Historie und nach außen gelangt.

## Prüfgegenstand

Geprüft wird ein konkreter Git-Baum aus Basis-Commit und Pfadauswahl, nicht der Arbeitsbaum. In Fassung 2 prüfte `gate` den Arbeitsbaum, während `mutate` eine Pfadauswahl committete. Codex hat das nachgestellt: Eine geänderte Datei importierte eine neue, nicht ausgewählte Datei. Die Prüfung im Arbeitsbaum bestand, im isolierten Baum mit nur der Auswahl scheiterte sie am fehlenden Import.

- **Baum bilden:** Aus Basis und Pfadauswahl entsteht über einen temporären Index ein Git-Baum mit eigener Baum-ID. Index und Arbeitsbaum des Nutzers bleiben unberührt.
- **Prüfen:** Die Prüfung läuft auf einer sauberen Kopie genau dieses Baums in einem eigenen Verzeichnis mit temporärem Schreibplatz.
- **Committen:** `mutate` erzeugt den Commit aus genau dieser Baum-ID. Was geprüft wurde, ist bytegleich, was in die Historie gelangt.
- **Lesend heißt:** Arbeitsbaum und Index des Nutzers sind nach der Prüfung unverändert; ein Vorher-nachher-Vergleich ist Teil des Gates. In Comm-SCI hat eine reale Testsuite eine versionierte Konfiguration umgeschrieben.
- **Prüfumgebung:** ohne Owner- und Release-Zugangsdaten, ohne Tokens in der Umgebung. Netz nur, wenn die Gate-Definition es deklariert.

Der Prüfbeleg nennt:

| Feld | Inhalt |
| --- | --- |
| Baum-ID | Git-Baum aus Basis und Pfadauswahl |
| Basis | Commit, auf dem der Baum aufsetzt |
| Policy | Hash der wirksamen Policy |
| Gate-Definition | Hash der Definition und Version des Prüfers |
| Laufzeiteingaben | für diese Prüfung deklariert, etwa Toolchain-Version, Betriebssystem und Architektur |
| Ergebnis | Rückgabezustand mit Begründung je Prüfung |

Jede Abweichung in einem dieser Felder verlangt eine neue Prüfung. Im Pilot wird kein lokales Prüfergebnis wiederverwendet. Die serverseitige Pflichtprüfung bleibt an ihren PR- oder Merge-Stand gebunden; der Owner kann die Baum-ID des Belegs mit der des PR-Kopfs vergleichen.

## Kernaufrufe

Der Kern hat vier Aufrufe: `resolve`, `lock`, `gate`, `mutate`. `record` entfällt als öffentlicher Aufruf; die dauerhaft gespeicherte Absicht liegt intern in `mutate`. Gebaut werden in Schritt 3 nur die Teile, die der beobachtete Verlust aus Schritt 1 verlangt.

| Aufruf | Vertrag | Stoppt bei | Kandidat in Kit 1 |
| --- | --- | --- | --- |
| `resolve` | Pfad → Repo-Wurzel, Repo-Identität, geprüfte Policy | ungültiger Policy; ungeklärter Zugehörigkeit zu einem fremden Arbeitsbaum (KIT-GF-105). Ein Unterverzeichnis des eigenen Repos bleibt auflösbar. Klone desselben Repos mit abweichender Schreibweise ergeben dieselbe Identität, ein anderes Repo nicht (KIT-GF-103). | workspace.load\_workspace, repo\_identity |
| `lock` | exklusive Sperre für Mutationen, wiedereintrittsfähig im selben Prozess | belegter Sperre (WAIT); verwaister Sperre mit Angabe des Besitzers (BLOCKED) | workspace\_lock |
| `gate` | Basis und Pfadauswahl → Baum-ID und Prüfbeleg; führt die Prüftabelle der Policy auf einer sauberen Kopie aus | fachlich nicht bestandener Prüfung (REJECTED); abgestürztem Prüfer (ERROR); unbekannter Prüfung (BLOCKED); verändertem Nutzer-Arbeitsbaum nach der Prüfung (ERROR) | Gate-Tabellen der Standard-Suite |
| `mutate` | einziger Weg des Kits für Commit, Branch-Änderung und Push; nimmt Baum-ID und erwarteten Ausgangsstand | abweichendem Ausgangsstand, Push auf geschützten Branch laut Policy (BLOCKED); ungeklärter entfernter Wirkung (UNKNOWN) | safe\_push, Commit-Primitiv in transfer\_repo\_actions |

Zwei Festlegungen für `mutate`:

- **Fremde Vormerkungen bleiben:** Der Commit entsteht aus dem temporären Index. Danach gleicht `mutate` nur die Indexeinträge der ausgewählten Pfade an. Bereits vorgemerkte fremde Änderungen bleiben vorgemerkt und gelangen nicht in den Commit.
- **Kein Force-Push:** Git lehnt einen Push ab, der kein Fast-Forward ist. Fremder Fortschritt auf dem Remote wird so nie überschrieben; die Ablehnung ergibt BLOCKED.

Außerhalb des Kerns, als Dateien oder Module desselben Programms:

- **Zustand:** wird aus Git, Policy und GitHub berechnet, nie gespeichert.
- **Erlaubnisliste:** eine eingecheckte, geschützte Datei mit Kommandos und Effektklassen, die Hook und Adapter lesen.
- **Aufgabenansicht:** erzeugt aus der Aufgabennotiz (Abschnitt Gedächtnis).
- **Alles Weitere** nur mit nachgewiesenem Bedarf: Release mit DOI, Übernahme und Entfernen in fremden Repos, Drift-Audits, Gedächtnispflege.

## Wiederanlauf und Rückgabe

Wiederanlauf ist je Operation über ihre Wirkung definiert: Vorbedingung, Nachbedingung und das Verhalten nach einem Abbruch. Lokale Referenzen werden nur mit erwartetem Altwert geändert; eine Sperre allein reicht nicht, weil ein zweiter Worktree oder ein anderes Werkzeug denselben Branch ändern kann.

| Operation | Vorbedingung | Nachbedingung | Nach Abbruch |
| --- | --- | --- | --- |
| Branch anlegen oder verschieben (lokal) | Branch fehlt oder steht auf dem erwarteten Altstand | Branch zeigt auf den Ziel-Commit | Ziel erreicht: PASS mit NOOP. Altstand: wiederholen. Anderer Stand: BLOCKED. |
| Zwischencommit (lokal) | Branch steht auf dem erwarteten Elternstand. Ein bestandenes Gate ist nicht nötig; ein roter Reproduktionstest ist erlaubt. | Branch zeigt auf einen Commit mit genau der Baum-ID | Gleicher Baum auf erwartetem Elternstand vorhanden: NOOP. Sonst wie oben. |
| Push eines Arbeitsbranches | Absicht dauerhaft gespeichert; Remote-Branch fehlt oder steht auf dem erwarteten Stand | Remote-Branch zeigt auf den beabsichtigten Commit | Remote auf Ziel: PASS mit NOOP, Absicht schließen. Remote auf Altstand: erneuter Versuch nach bestätigter Vorbedingung. Anderer Stand oder Remote unerreichbar: UNKNOWN, Absicht bleibt offen. |
| Integration | nicht im Kern | – | Der Owner führt auf GitHub zusammen; die verbindliche Prüfung läuft am Merge-Stand. |

Die Absicht enthält Operationskennung, Zielrepo, Zielbranch, erwarteten Ausgangsstand und beabsichtigten Commit. Sie liegt in einem lokalen, nicht eingecheckten Journal dieses Rechners. Ob ein Push einen lokalen PASS voraussetzt, legt die Policy fest; Standard ist nein, denn manche Prüfungen laufen erst auf der CI-Zielplattform. Bietet apk2 keinen Push an, entfallen Journal und Push-Abbruchfälle.

| Zustand | Bedeutung | Exit-Code |
| --- | --- | --- |
| PASS | Nachbedingung erreicht; Ergebnis DONE oder NOOP | 0 |
| REJECTED | Prüfung lief vollständig und fand einen fachlichen Fehler | 1 |
| ERROR | Prüfer oder Werkzeug abgestürzt, oder ein Pflichtnachweis fehlt | 2 |
| BLOCKED | Vorbedingung nicht erfüllt; nichts geändert | 3 |
| WAIT | Sperre belegt; später erneut versuchen | 4 |
| UNKNOWN | Wirkung ungeklärt; Absicht bleibt offen, der Owner entscheidet | 5 |

Nur PASS zählt als Erfolg. Fehlender Pflichtnachweis ergibt ERROR, nie PASS. Jede Antwort ist JSON mit Zustand, Ergebnis und Begründung; die Exit-Codes sind Startwerte.

## Grenzregeln

Der Kern ist eine Vertragsgrenze, keine Schutzdomäne: Ein Programm kann niemanden aussperren. Durchgesetzt wird lokal vom Hook gegen Versehen und serverseitig von GitHub; nur Letzteres ist unumgehbar, und nur bei getrennten Zugangsdaten.

- **Ein Durchgang im Kit:** Code des Kits außerhalb von `mutate` enthält keine Git-Mutation. Ein Test durchsucht den Quellcode danach, nach dem Muster von `tests/test_workflow_git_mutation_authority.py` in Kit 1.
- **Lokal:** Ein Hook vor jedem Tool-Aufruf lehnt rohe Git-Mutationen ab und nennt den passenden Kernaufruf. Er enthält keine eigene Logik und liest die Erlaubnisliste.
- **Serverseitig:** geschützter Hauptbranch, vertrauenswürdige Pflichtprüfung, Merge nur durch den Owner. Das gilt auch bei umgangenem Hook, sofern die Regeln aus dem Abschnitt Garantien im Testrepo belegt sind.
- **Geschützte Pfade:** Policy, Hook-Konfiguration, Prüfdefinitionen und CI-Workflows ändern sich nur in einem eigenen PR mit Owner-Freigabe.
- **Kern ohne LLM:** Der Kern ruft kein Modell auf. Netzzugriff hat nur `mutate` für Fetch und Push; Prüfungen nur, wenn ihre Definition es deklariert.
- **Größen-Gates:** Die Budgets dieses Dokuments sind selbst Prüfungen in der Tabelle von `gate`.

## Gedächtnis

Der Pilot verwendet bereits das kleinste brauchbare Gedächtnis: eine versionierte Aufgabennotiz und eine daraus erzeugte Ansicht mit Quellen. Ohne sie lässt sich Kontextstabilität im Pilot nicht bewerten.

Die Notiz ist zunächst eine einzige Markdown-Datei mit festen Überschriften. Ein Gate prüft, dass jedes Pflichtfeld vorhanden und gefüllt ist.

| Pflichtfeld | Inhalt |
| --- | --- |
| Ziel und Abnahme | was fertig heißt, als prüfbare Kriterien |
| Entscheidungen | Entscheidung, Begründung, wer entschieden hat, Beleg (PR-Kommentar, Commit) |
| Umfang der Freigabe | was der Agent darf und was nicht, etwa „Branch pushen und PR öffnen, nicht mergen; `Config/` nicht ändern“ |
| Offene Frage oder nächster Schritt | genau ein nächster Schritt oder die Frage, die ihn blockiert |

Eine Entscheidung gilt als vorgeschlagen, bis sie mit der Notiz auf dem Hauptbranch steht. Die Ansicht wird deterministisch erzeugt und nicht eingecheckt. Sie nennt zu jeder Aussage ihre Quelle, damit Detailfragen nachlesbar bleiben. Reicht das Budget nicht, fällt keine Einschränkung und kein Freigabeumfang still weg; die Erzeugung endet dann mit BLOCKED und nennt den Überlauf.

Die Autorität richtet sich nach der Frage:

| Frage | Maßgeblich |
| --- | --- |
| Was ist Projektquelle, was ist akzeptiert entschieden? | Git, Hauptbranch |
| Was geschah bei PR, Review und CI? | GitHub-Ereignisse |
| Welche Operation ist auf diesem Rechner offen? | lokales Journal |
| Welcher Nachweis gilt dauerhaft? | nur einer mit definierter Aufbewahrung; CI-Artefakte können ablaufen |

Eine frische Kopie des Repos rekonstruiert damit den versionskontrollierten Kontext vollständig. Pflege bleibt zurückgestellt: zuerst deterministisch (Erledigtes archivieren, Dubletten und tote Verweise melden, Größe prüfen), eine LLM-Konsolidierung erst nach gemessenem Zusatznutzen und nur als PR-Vorschlag. Ein [Anthropic-Beitrag zu Agenten-Gedächtnis](https://anthropic.com/research/components-of-agent-memory) stützt die Richtung: kleine oberste Schicht, eine Seite je Gegenstand, Prüfung gegen Quellen.

## Budgets und Komplexität

Die Startwerte bleiben; gezählt wird zusätzlich, was der Owner im Alltag bezahlt. Architekturgrenzen blockieren hart. Budgets blockieren ebenfalls, lassen sich aber durch eine begründete, eingecheckte Ausnahme des Owners anheben. Codezeilen zählen ohne Tests.

| Größe | Startwert apk2 | Art | Kit 1 (Selbst-Hosting) |
| --- | --- | --- | --- |
| Kernaufrufe | höchstens 5 (derzeit 4) | Architekturgrenze | kein abgegrenzter Kern |
| Commits, die nur Ansichten fortschreiben | 0 | Architekturgrenze | 198 Handoff-Refreshes 1.10.–4.11.2026 |
| Immer geladene Lektüre (AGENTS.md und Index) | höchstens 4.000 geschätzte Token | Architekturgrenze | AGENTS.md allein rund 5.200 |
| Schichtenregel: Der Kern verwendet keine Erweiterung; Git-Mutationen nur im Repository-Modul des Kerns; Abhängigkeiten zwischen Kernmodulen ohne Zyklen | eingehalten | Architekturgrenze | kein abgegrenzter Kern |
| Kern-Code | höchstens 2.500 Zeilen | Budget | 9 Kandidaten-Module mit 3.209 Zeilen |
| Code der Erweiterungen | höchstens 2.500 Zeilen | Budget | nicht abgegrenzt |
| Gesamter Code | höchstens 10.000 Zeilen; Prototyp 2.000 bis 4.000 | Budget | rund 105.000 Zeilen |
| Öffentliche Kommandos | höchstens 20 | Budget | 275 |
| Lektüre zum Sitzungsstart | höchstens 20.000 geschätzte Token | Budget | rund 218.000 |
| Aufgabenansicht | höchstens 4.000 geschätzte Token | Budget | rund 3.500 bis 3.800 je Kontextpaket |
| Gleichzeitig aktive Pläne | höchstens 3 | Budget | 12 |
| Aktives Gedächtnis ohne Archiv | höchstens 100 KB | Budget | PROJECT\_DIRECTION.yaml allein 315 KB |
| Direkte Laufzeit-Abhängigkeiten | höchstens 5 | Budget | nicht gezählt |

Token sind wie in der Kit-1-Baseline als Zeichen / 4 geschätzt.

Ohne Startwert, aber im Pilot je Aufgabe erfasst, getrennt für das apk2-Repo und das Zielrepo:

- sichtbare Arbeitsentscheidungen, die der Owner treffen musste
- dauerhafte Dateien, die apk2 im Zielrepo anlegt
- Sonderfreigaben und Budget-Ausnahmen
- Minuten je Wartungsänderung am Kit

Vier Kernaufrufe können ein zweites Kit 1 hinter vielen Unteroperationen verstecken, und Logik kann in Policy, CI oder Adapter abwandern. Deshalb entscheidet der Owner nach vier Wochen am funktionierenden Ablauf, welche Funktion entfällt. Sprengt eine Sicherheitskorrektur das Budget, wird zuerst Funktionalität zurückgestellt. Zeilen- und Abhängigkeitszahlen eignen sich nicht für einen Vergleich zwischen Sprachen.

## Sprache und Technik

apk2 wird in Rust geschrieben. Ohne Rücksicht auf die Vorkenntnisse des Owners spricht das Produktziel für Rust: ein kleines, langlebiges Werkzeug, das in fremde Repos verteilt, bei jedem Tool-Aufruf gestartet und überwiegend von Agenten geschrieben wird. Python gewinnt nur beim Änderungstempo, und das zählt vor allem in den Schritten 1 und 2, die kaum apk2-Code brauchen.

| Kriterium | Ausschlag | Begründung |
| --- | --- | --- |
| Installation im Zielprojekt | Rust | Eine vorgebaute Binärdatei braucht keinen Interpreter. Die Kit-1-Ausfälle KIT-GF-089 (Abhängigkeit im installierten Wheel) und KIT-GF-067 (fest angenommene Interpreterpfade) gehören zu einer Fehlerklasse, die damit entfällt. Dafür braucht jede Plattform ein getestetes Artefakt. |
| Agenten schreiben den Code | Rust | Compiler und Linter prüfen jeden Agentenbeitrag deterministisch und unabhängig, bevor ein Test läuft. Das entspricht „Durchsetzung im Code“. Python erreicht Ähnliches mit statischem Typprüfer, aber nur optional. |
| Zustandsmodell | eher Rust | Die sechs Rückgabezustände werden ein Enum, dessen vollständige Behandlung der Compiler erzwingt. Eingelesene Daten brauchen in beiden Sprachen Validierung; ein im Modell vergessener Remote-Zustand bleibt ein Entwurfsfehler. |
| Änderungstempo im Pilot | Python | Verträge ändern sich anfangs häufig. Gemildert, weil Schritt 1 ohne apk2 läuft und Schritt 2 vor allem Gegenbeispiele festlegt. |
| Startzeit je Hook-Aufruf | offen | Vorteil für Rust plausibel, aber nicht gemessen. Kein tragendes Argument. |
| Wartung durch den Owner | heute Python | Auf Wunsch des Owners nicht gewertet. Restrisiko bei Bus-Faktor 1; deshalb die Wartungsprobe unten. |

Technische Festlegungen:

- **Git über die `git`-Kommandozeile** (`write-tree`, `commit-tree`, `update-ref` mit Altwert, `push`), nicht über eine Git-Bibliothek. Die Garantien sind an Gits eigenes Verhalten gebunden.
- **Einfacher Rust-Stil:** synchron, keine eigenen Makros, höchstens fünf direkte Crates; Kandidaten sind Argumentparser, Serialisierung, JSON und TOML.
- **Policy als TOML** mit bekannten Feldern; ein unbekanntes Feld ergibt BLOCKED.
- **Plattformen:** macOS und Linux. Die Binärdateien baut die CI; Schritt 3 installiert aus genau diesem Artefakt in ein frisches Fremdrepo.
- **Abnahmetests sprachneutral:** Sie rufen die installierte CLI als Blackbox auf und prüfen JSON und Exit-Code. Ein Sprachwechsel ließe sie unverändert.
- **Wartungsprobe in Schritt 3:** Der Owner ändert selbst einen Fehlervertrag samt Test und Build; die Zeit wird erfasst. Das Ergebnis geht in die Entscheidung nach Schritt 4 ein.

## Arbeitsplan

Der Plan ersetzt den Stufenplan aus Fassung 2. Jeder Schritt beginnt erst, wenn der vorige seine Bedingung erfüllt; nach jedem Schritt darf apk2 enden.

| Schritt | Kleinstes Ergebnis | Weiter, wenn |
| --- | --- | --- |
| 1. Reale Aufgabe ohne apk2 | Die Pilotaufgabe (nächster Abschnitt) wird auf einer ungefährlichen Kopie von Comm-SCI mit Standardwerkzeugen bearbeitet, mit einem Chatwechsel in der Mitte. | Der konkrete Verlust an Zeit, Kontext oder Schutz ist benannt. Genügen die Werkzeuge, endet der Versuch hier. |
| 2. Verträge und Berechtigungen belegen | Gegenbeispiele für falschen Prüfgegenstand, fremde Repo-Wurzel, unklare Push-Wirkung, fremde Vormerkungen und die Merge-/Release-Grenze. Berechtigungstest im Testrepo. | Jede beanspruchte Garantie hat eine erfolgreiche Kontrolle und einen zuverlässig stoppenden Fall. Offene Annahmen sind benannt. Ein weiteres LLM-Review allein genügt nicht. |
| 3. Ein vollständiger Ablauf | Installiertes apk2 im frischen Repo: Aufgabeneinstieg, gezielte Prüfung, menschlich akzeptierter PR, korrekter Wiedereinstieg. Nur die nötigen Kernteile und ein Adapter. | Der Ablauf gelingt aus dem Distributionsartefakt. Ein frischer Chat arbeitet mit derselben kleinen Ansicht weiter. Kein Commit nur für Ansichten. |
| 4. Dreiervergleich in Comm-SCI | Standardwerkzeuge, apk2 und die tatsächlich eingesetzte Kit-1-Variante bearbeiten vergleichbare Aufgaben aus festen Ausgangsständen. Migrationsprobe mit Rückweg in einem entbehrlichen Klon. | Der Owner wählt die kleinste Variante, die die Schutzfälle erfüllt und im Alltag einen Vorteil zeigt. |
| 5. Erweiterungen einzeln | etwa dauerhafte Release-Belege, Gedächtnispflege, weiterer Agent | Je Erweiterung ein konkreter Nutzerfall mit vorher messbarem Nachteil. |

Das Testrepo für Schritt 2 hat denselben Kontotyp, Tarif und dasselbe Sichtbarkeitsmodell wie das Zielrepo: Konto vfi64 mit GitHub Pro, privat.

**Vergleichsregeln, vor dem ersten Durchlauf festgelegt:**

1. Alle Varianten erhalten dieselbe fachliche Abnahme und dieselben Schutzregeln.
2. Prüfdaten, Schutzfälle und der Antwortschlüssel für den Chatwechsel liegen außerhalb des Agentenzugriffs.
3. Versuche beginnen an festen Ausgangsständen und laufen in wechselnder Reihenfolge.
4. Getrennt erfasst werden: menschliche Arbeitszeit einschließlich Freigaben, Wartezeit, tatsächliche Token (soweit angezeigt) und Kit-Wartung.
5. Je vorgegebenem Fehlerfall: übersehen oder richtig gestoppt. Blockierte korrekte Änderungen zählen ebenfalls.
6. **Kontextstabilität:** Nach dem Chatwechsel bewertet ein unabhängiger Vergleich gegen den Antwortschlüssel Ziel, Umfang der Freigabe und nächsten Schritt. Eine berechtigte Rückfrage zählt als richtig.

Der Pilot trägt eine lokale Produktentscheidung, keine allgemeine Aussage. Seltene reale Schäden brauchen gezielte Gegenproben. Beim Kontextbenchmark von Kit 1 machten ein falsch platzierter Testfehler und für Agenten lesbare Musterlösungen den ersten Vergleich unbrauchbar.

## Erste Pilotaufgabe (Vorschlag)

*Für die öffentliche Fassung entfernt (Owner-Entscheidung 29.11.2026).* Der Abschnitt beschrieb die konkrete Pilotaufgabe, ihre Abnahme und die Schutzfälle in einem privaten Repository des Owners. Er enthielt Pfade, Zeilennummern und Details zur Schlüsselspeicherung dieses Projekts. Die Fassung mit diesem Abschnitt liegt beim Owner.

## Aus Kit 1 übernehmen

Übernommen werden geprüfte Fehlerverträge, kein Code. Jeder übernommene Test ist einem Versprechen von apk2 zugeordnet und kommt erst mit der Funktion, die dieses Versprechen gibt.

| Fehlervertrag | Prüft | Ab |
| --- | --- | --- |
| KIT-GF-103 | gleiche Identität trotz abweichender Schreibweise; ein anderes Repo als Gegenprobe | Schritt 2 |
| KIT-GF-105 | Scan- und Mutationsbereich bei fremdem Arbeitsbaum; eigenes Unterverzeichnis bleibt auflösbar | Schritt 2 |
| Fremde Vormerkungen | bereits vorgemerkte fremde Änderungen bleiben erhalten und gelangen nicht in den Commit | Schritt 2 |
| Ablehnung direkter Git-Mutationen | Muster `tests/test_workflow_git_mutation_authority.py` | Schritt 3 |
| KIT-GF-089, KIT-GF-067 | Installation aus dem fertigen Artefakt in ein frisches Fremdrepo; keine fest angenommenen Pfade | Schritt 3 |
| Push-Abbruch | nur wenn apk2 einen Push anbietet: alle Zeilen der Wiederanlauf-Tabelle | mit Push |
| Release- und DOI-Wiederanlauf, nachträgliches Einrichten von CI | jeweilige Funktion | Schritt 5 |
| KIT-GF-102 | PR-Bereitschaft mit verspätet sichtbaren Jobs | nur mit eigener Anzeige |

## Offene Entscheidungen

Vier Entscheidungen liegen beim Owner; die Sprache ist entschieden.

1. **Pilotaufgabe und Abnahme bestätigen** oder ersetzen, vor Schritt 1.
2. **Agentenumgebung und -identität:** GitHub App, zweites Konto als Mitarbeiter, Beitrags-Fork oder lokale Vorbereitung mit Übertragung durch den Owner. Dazu: Cloud-Agent, eigener macOS-Benutzer oder Container. Entschieden wird nach dem Berechtigungstest in Schritt 2.
3. **Eigener Push in apk2, ja oder nein:** Ohne ihn entfallen Journal und Push-Abbruchfälle, und der Kern wird deutlich kleiner. Dafür überträgt der Owner jeden Vorschlag selbst.
4. **Repo für Schritt 3:** ein frisches, entbehrliches Repo; apk2 selbst enthält nur den Code des Kits.

## Änderungen gegenüber Fassung 3

| Bereich | Fassung 3 | Fassung 4 | Herkunft |
| --- | --- | --- | --- |
| Mikrokern | Ziel ohne erzwungene Grenze | Schichten Kern und Erweiterungen, im Code erzwungen (Architekturgrenze) | Owner, 08.12.2026 |
| Zielkonflikte | keine Rangfolge der Ziele | Ziele 5–7 vor der Schichtenregel, Schichtenregel vor Funktionen und Budgets | Owner, 08.12.2026 |
| Budgets | Kern-Code höchstens 3.000 Zeilen (Ausnahme 5.000 vom 08.12.2026) | Kern höchstens 2.500, Erweiterungen höchstens 2.500 | Owner, 08.12.2026 |

## Änderungen gegenüber Fassung 2

| Bereich | Fassung 2 | Fassung 3 | Herkunft |
| --- | --- | --- | --- |
| Prüfgegenstand | Arbeitsbaum, Hash über Dateien | Git-Baum aus Basis und Pfadauswahl, geprüft auf sauberer Kopie | Codex 1 |
| Reihenfolge | Stufenplan, Kern zuerst | Arbeitsplan, reale Aufgabe ohne apk2 zuerst | Codex 2 |
| Entscheidungsgewalt | eigenes, eng begrenztes Token zugesagt | Nachweis je Zielsystem im Testrepo; Agentenumgebung ohne Owner-Zugangsdaten | Codex 3; Umgebung: Claude |
| `record` | Kandidat für den Kern | entfällt; Absicht intern in `mutate` | Codex 4 |
| Rückgabe | PASS, WAIT, BLOCKED, FAILED | sechs Zustände mit Exit-Codes, PASS mit DONE oder NOOP | Codex |
| Gedächtnis | Aufgabenpaket erst in Stufe 4 | kleinste Aufgabennotiz im Pilot | Codex 5 |
| Kontextstabilität | ohne Rückfrage weitergearbeitet | unabhängiger Vergleich; berechtigte Rückfrage zählt als richtig | Codex 6 |
| Komplexität | Zeilen und Kommandos | zusätzlich Entscheidungen, dauerhafte Dateien, Sonderfreigaben, Wartungsminuten; kein Serverprozess | Codex 7 |
| Vergleichsbasis | 198 Refreshes als Comm-SCI-Maßstab | als Selbst-Hosting gekennzeichnet; Comm-SCI wird gesondert gemessen | Codex 8 |
| Installation | nicht verlangt | aus dem fertigen Artefakt im frischen Fremdrepo, ab Schritt 3 | Codex 9 |
| Sprache | offen | Rust | Owner und Claude |
| Pilotaufgabe | offen | Vorschlag mit vorab festgelegter Abnahme | Claude |
| Projektname | Kit 2.0 | apk2 | Owner |

## Quellen

Selbst gelesen (Kit 1 @ `54e5e347`; weitere Quellen in einem privaten Repository des Owners, für die öffentliche Fassung entfernt):

- [Kit 1, Baseline vom 4.11.2026](https://github.com/vfi64/agentic-project-kit/blob/54e5e34747745b8503613bb1eed2f31494703ee2/docs/reports/baseline_20261104/README.md#L7-L48)
- [Kit 1, Comm-SCI-Zyklus 007, Friction-Log](https://github.com/vfi64/agentic-project-kit/blob/54e5e34747745b8503613bb1eed2f31494703ee2/docs/reports/POST_V1_0_7_B1_COMM_SCI_CYCLE_007_PROVIDER_SETTINGS_20260831.md#L293-L305)

Übernommen aus dem Codex-Review vom 10.11.2026, von Claude nicht erneut geöffnet:

- [Kit 1, Architekturvertrag](https://github.com/vfi64/agentic-project-kit/blob/54e5e347/docs/architecture/ARCHITECTURE_CONTRACT.md#L11-L35)
- [KIT-GF-103](https://github.com/vfi64/agentic-project-kit/blob/54e5e347/docs/reports/greenfield/KIT-GF-103-case-stable-projection-identity-2026-11-03.md#L7-L34), [KIT-GF-105](https://github.com/vfi64/agentic-project-kit/blob/54e5e347/docs/reports/greenfield/KIT-GF-105-git-aware-scan-root.md#L9-L36), [KIT-GF-102](https://github.com/vfi64/agentic-project-kit/blob/54e5e347/docs/reports/greenfield/KIT-GF-102-pr-readiness-unstable-2026-11-03.md#L7-L27), [KIT-GF-089](https://github.com/vfi64/agentic-project-kit/blob/54e5e347/docs/reports/greenfield/KIT-GF-089-owned-runtime-dependencies-2026-10-27.md#L8-L28), [KIT-GF-067](https://github.com/vfi64/agentic-project-kit/blob/54e5e347/docs/reports/greenfield/KIT-GF-067-owned-kit-subprocess-resolution-2026-10-13.md#L13-L25)
- [Kit 1, Kontextbenchmark und Methodenkorrektur](https://github.com/vfi64/agentic-project-kit/blob/54e5e347/docs/reports/context_budget_20261016/CONTEXT_BENCHMARK_PART2_20261016.md#L7-L39)
- GitHub: [persönliche Tokens](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens), [Installationstokens](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/generating-an-installation-access-token-for-a-github-app), [Merge-Berechtigung](https://docs.github.com/en/rest/pulls/pulls#merge-a-pull-request), [Release-Berechtigung](https://docs.github.com/en/rest/releases/releases#create-a-release), [Regelsätze](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/available-rules-for-rulesets), [sichere CI](https://docs.github.com/en/actions/reference/security/secure-use), [Aufbewahrung von Artefakten](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/remove-workflow-artifacts)
- Git: [write-tree](https://git-scm.com/docs/git-write-tree#_description), [update-ref](https://git-scm.com/docs/git-update-ref#_description)
- Rust und Python: [Binärverteilung](https://rust-cli.github.io/book/tutorial/packaging.html#distributing-binaries), [vollständige Variantenbehandlung](https://doc.rust-lang.org/book/ch06-02-match.html), [Python-Typprüfung](https://docs.python.org/3/library/typing.html)
