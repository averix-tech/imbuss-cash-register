# Kartenterminal einrichten und abgleichen

**Schicht → Kartenterminal** zeigt den aktiven Anbieter. Nach einem Update bleibt **Manuell** ausgewählt. Bargeld und manuelle Zahlungen funktionieren ohne Onlinezugang der Kasse. Für echte automatische Belastungen muss die RKSV-Inbetriebnahme abgeschlossen sein. Ein Verbindungstest löst keine Zahlung aus.

## Stand der Integration

| Auswahl | Anbindung und Voraussetzung | Abbruch, Rückzahlung | PAX A920 Pro in Österreich |
| --- | --- | --- | --- |
| Manuell | Separates Terminal, Betrag von Hand eingeben | Beides am Terminal, Erfolg danach bestätigen | Mit funktionsfähiger Händleranwendung manuell verwendbar |
| SumUp | [Cloud API](cloud-payments.md), gekoppelter Solo, eigener [Zahlungsdienst](gateway.md) | Laufende Zahlung abbrechen, vollständigen Kartenanteil erstatten | Kein unterstützter Cloud-Leser nachgewiesen |
| Stripe Terminal | [Servergesteuerter Leser](cloud-payments.md), Händlerkonto, Standort und [Zahlungsdienst](gateway.md) | Abbruch und vollständige Erstattung des Kartenanteils | Kein unterstützter Stripe-Leser nachgewiesen |
| Worldline | [ZVT über TCP](local-payments.md), passende ep2-Software und Terminaldrucker | Beides am Terminal | Freischaltung und Antwortformat ungeklärt |
| hobex | [ZVT über TCP](local-payments.md) mit Terminaldrucker, keine TECS-Anbindung | Beides am Terminal | Freischaltung und Antwortformat ungeklärt |

Automatisierte Tests verwenden lokale HTTP-Antworten, simulierte ZVT-Nachrichten und ein lokales Zahlungsjournal. Die Abnahme mit Händlerkonten, Zahlungsgeräten, Netzbetreiber und Windows-Hardware steht aus. Die Aufschrift PAX A920 Pro bezeichnet die Hardware. Vor der Auswahl beim Betreiber die installierte Zahlungsanwendung und die freigeschaltete Kassenschnittstelle erfragen.

## Einrichtung durch die Leitung

1. Für SumUp oder Stripe den [Zahlungsdienst bereitstellen](gateway.md). Für Worldline oder hobex das [ZVT-Profil und das isolierte Netz prüfen](local-payments.md). Ein Gerät exklusiv einer Kasse zuordnen.
2. Unter dem Windows-Kassenkonto **Anmeldeinformationsverwaltung → Windows-Anmeldeinformationen → Generische Anmeldeinformationen hinzufügen** öffnen. Als Adresse genau den in der Kasse angezeigten Namen eintragen, beispielsweise `Imbuss/stripe/acct_…`. Benutzername frei wählbar. Als Kennwort den Kassentoken des Zahlungsdienstes oder bei ZVT das Gerätepasswort hinterlegen. API-Schlüssel bleiben auf dem Server. Die RKSV-Karten-PIN hat damit nichts zu tun.
3. Unter Linux kann der geheime Wert im Standardschlüsselbund hinterlegt werden. Zum Beispiel fragt `secret-tool store --label=Imbuss imbuss-payment Imbuss/stripe/acct_…` interaktiv nach dem Wert. Nur einen passenden Eintrag anlegen.
4. Anbieter wählen, Händlerkennung und Leser-ID oder ZVT-Terminaldaten eintragen. Neue Cloud-Leser über **Neues Lesegerät koppeln** registrieren. Die Anzeige des Lesers und die Zuordnung im Anbieterportal kontrollieren.
5. **Verbindung testen** und **Speichern**. Bei ZVT prüft der Test nur die Erreichbarkeit des Ports. Der Testmodus der Cloud-Anbieter dient ausschließlich der Verbindungsprüfung. Ein Wechsel ist bei reservierter Zahlung gesperrt. Vor einem Wechsel auch offene Erstattungen abgleichen und für spätere Stornos den bisherigen Zugang erhalten.

## Bedienung

Für den Gesamtbetrag über der Taste **Kassieren** den Anbieter oder **Karte manuell**
antippen. Unter **Kassieren** stehen dieselben Wege in **Karte** und
**Bar + Karte** zur Verfügung. Beim Teilen Kartenanteil und geplantes
Bargeld eingeben. **Zahlung vorbereiten** sichert den manuellen Vorgang.
**Terminal starten** sichert den Vorgang und sendet nur den Kartenanteil.
Die gewählte Art bleibt bei einem Neustart erhalten. Betrag am Gerät prüfen und den Gast dort bezahlen lassen. Reine Kartenverkäufe werden bei Erfolg gebucht. Bei Mischzahlung anschließend Bargeld nehmen und **Bargeld erhalten & buchen** drücken. Nach einem Druckfehler den Beleg nachdrucken.

**Abgelehnt oder abgebrochen** erlaubt die Rückkehr zur Bestellung. Bei ZVT am Gerät abbrechen. Bei Cloud-Lesern zählt die bestätigte Antwort auf einen Abbruch. Während der Prüfung keine neue Zahlung auslösen.

**Unklarer Status** erfordert einen Abgleich. Bei Cloud-Lesern zuerst **Status prüfen**. Bei fehlender Verbindung den Dienst wiederherstellen. Nach einem Neustart kontrolliert die Kasse den gespeicherten Stand. Nur bei „Noch nicht gestartet“ darf ein bisher ungesendeter Auftrag gestartet werden. Ein bereits bezahlter Kartenanteil bleibt gespeichert.

**Mit Anbieter abgleichen** ist nur bei unklarem Ausgang ohne gespeicherte Anbieterreferenz verfügbar. Die Leitung muss vor der Entscheidung Terminaljournal und Anbieterportal auf eine endgültige Buchung prüfen. Uhrzeit, Händler, Gerät und Betrag abgleichen, Beleg- oder Supportvermerk ohne Kartendaten eingeben und nur das nachgewiesene Ergebnis übernehmen. Die Bestätigung wird mit dem Vorgang gespeichert. Ungeklärte Fälle beim Anbieter klären. Bei vorhandener Referenz bleibt die automatische Prüfung maßgeblich.

**Storno** erzeugt eine Gegenbuchung. Bei automatisch bestätigten SumUp- und Stripe-Verkäufen fordert die Kasse die vollständige Erstattung des ursprünglichen Kartenanteils an. Im Verlauf **Erstattung prüfen** verwenden. Bei einer Unterbrechung vor dem Auftrag kann **Kartenerstattung anfordern** erscheinen. Keine zweite Erstattung am Gerät auslösen. Bei manuellen, am Terminal abgeglichenen oder ZVT-Zahlungen am ursprünglichen Terminal erstatten und erst nach Erfolg im Verlauf bestätigen. Baranteile separat auszahlen.

## Daten und Wiederherstellung

Die additive Migration `terminal_journal.sql` erweitert `checkout.sqlite3`. Reservierung und Terminalauftrag sowie Bestätigung und Zahlungsstatus werden jeweils gemeinsam geschrieben. Die bestehende Datensicherung umfasst die Einstellungen und alle Versuche einschließlich der ursprünglichen Zuordnung, Beträge in Eurocent, Referenzen, Zeitstempel und Erstattungsschlüssel. Nach einer Wiederherstellung Zugangsdaten separat bereitstellen, Gerätezuordnung prüfen und offene Vorgänge mit dem Anbieter abgleichen. Das serverseitige Journal getrennt sichern. Keine zweite aktive Kasse aus derselben Sicherung betreiben.
