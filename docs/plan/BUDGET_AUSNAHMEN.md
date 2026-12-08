# Budget-Ausnahmen

Ergänzung zu [Fassung 3, Abschnitt „Budgets und Komplexität“](VERFASSUNG_FASSUNG_3.md#budgets-und-komplexität).

| Datum | Größe | Startwert | Neuer Wert | Entschieden von | Begründung |
| --- | --- | --- | --- | --- | --- |
| 2026-12-08 | Kern-Code | 3.000 | 5.000 | Owner | Kern-Code stand bei 2.897 Zeilen. Die Korrekturen aus dem Wiederholungslauf P4 (N1–N3, N6) passen nicht in den Rest. Der Owner hebt das Budget an, statt Funktionen zurückzustellen. Bewusste Abweichung vom Grundsatz im Abschnitt „Budgets und Komplexität“, weil es sich um Korrekturen des Arbeitsablaufs handelt und nicht um Funktionszuwachs. Auflage: modular bleiben, siehe Dateigrenze. |
| 2026-12-08 | Zeilen je Quelldatei | – | 500 | Owner | Neue Grenze als Auflage zur Anhebung. Sie verhindert einen Monolithen. |
