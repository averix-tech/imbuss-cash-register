# Kartenzahlungen über SumUp und Stripe Terminal in Österreich

Das [Zahlungs-Gateway](gateway.md) benötigt Internetzugang. Die Kasse spricht mit dem Gateway, der Leser mit dem Anbieter. Einen Leser exklusiv einer Kasse zuordnen. Keine parallelen Zahlungen aus einer zweiten App oder direkt am Leser starten. Alle Beträge werden in EUR verarbeitet.

**PAX A920 Pro** gehört weder zu den [SumUp-Cloud-Lesern](https://developer.sumup.com/terminal-payments/readers/) noch zu den [für Österreich gelisteten Stripe-Terminal-Lesern](https://docs.stripe.com/terminal/payments/regional?integration-country=AT). Für ein vorhandenes PAX-Gerät beim Netzbetreiber nach der freigeschalteten Kassenschnittstelle und der konkreten Terminalsoftware fragen. [Lokale Anbindung](local-payments.md) separat prüfen.

## Zugang und Kopplung

Anbieterschlüssel ausschließlich auf dem Server hinterlegen. Die Kasse erhält nur den Zugang zum Gateway. Bei einem abgebrochenen Kopplungsversuch erst im Anbieterportal nachsehen, ob der Leser bereits registriert ist.

### SumUp

1. Einen [in Österreich erhältlichen Solo](https://www.sumup.com/de-at/solo-kartenlesegeraet/) mit aktueller Firmware und Internet verwenden. Beim Händlerkonto die Freigabe für [Cloud API](https://developer.sumup.com/terminal-payments/cloud-api/), Leser, Zahlungen, Transaktionsabruf und Erstattungen prüfen.
2. Den Händlercode und einen [geheimen API-Schlüssel](https://developer.sumup.com/tools/authorization/api-keys/) desselben Kontos verwenden. Dieser direkte Zugang gilt für das eigene Konto. Für den Zugriff auf fremde Händlerkonten ist eine separate Autorisierung nötig. Der Adapter unterstützt keine OAuth-Anmeldung.
3. Am Solo die Cloud-Kopplung starten. Den acht- oder neunstelligen [Kopplungscode](https://developer.sumup.com/api/readers/create/) eingeben und am Gerät bestätigen. Die Leser-ID beginnt mit `rdr_`. Der Verbindungstest prüft die Kopplung. Der aktuelle Onlinezustand ist damit nicht garantiert. Der Testmodus der Kasse schaltet das SumUp-Konto nicht in eine Sandbox um.

### Stripe Terminal

1. Für ein österreichisches Händlerkonto einen österreichischen Standort in Stripe Terminal anlegen. Für die servergesteuerte Anbindung eignen sich beispielsweise BBPOS WisePOS E und Stripe Reader S700.
2. Konto-ID `acct_…` und passenden [serverseitigen Schlüssel](https://docs.stripe.com/keys-best-practices) verwenden. Rechte auf Kontoabfrage, Terminal-Leser, PaymentIntents und Erstattungen begrenzen. Test- und Live-Daten getrennt halten.
3. Im Lesermenü einen Registrierungscode erzeugen. Den Code zusammen mit der Standort-ID `tml_…` zur [Registrierung](https://docs.stripe.com/api/terminal/readers/create) eingeben. Die Leser-ID beginnt mit `tmr_`. Der Verbindungstest prüft Konto, Modus, Leser-ID und Onlinezustand.

## Zahlung, Abbruch und Rückzahlung

- Erst die bestätigte Zahlung als bezahlt buchen. Bei Zeitüberschreitung oder Verbindungsverlust den Status desselben Vorgangs abrufen. Bei fehlender Anbieterreferenz oder Widersprüchen im Anbieterportal abgleichen. Bis zur Klärung weder erneut kassieren noch erneut erstatten.
- SumUp liefert beim [Checkout](https://developer.sumup.com/api/readers/create-checkout/) eine `client_transaction_id`. Das Gateway sendet Centbeträge und eine Vorgangskennung in der Beschreibung. Affiliate-Daten sind optional und werden ausgelassen. Die Bestätigung erfolgt über die [Transaktionsabfrage](https://developer.sumup.com/api/transactions/get/) mit Händlercode, Referenz, EUR und exaktem Betrag. Der [Abbruch](https://developer.sumup.com/api/readers/terminate-checkout/) betrifft die laufende Zahlung am Gerät. Das Gateway fordert ihn nur bei bestätigtem Status `PENDING` an. Wenn die Transaktion noch nicht abrufbar ist, am Leser abbrechen und das Ergebnis beim Anbieter prüfen. SumUp bestätigt den Abbruchauftrag asynchron.
- Stripe erstellt vor der [Zahlungsaufforderung](https://docs.stripe.com/terminal/payments/collect-card-payment?terminal-sdk-platform=server-driven) einen PaymentIntent mit automatischem Einzug. Das Gateway verwendet [Idempotenzschlüssel](https://docs.stripe.com/api/idempotent_requests) pro Schritt. Bei einem Abbruch prüft es die Leseraktion und den PaymentIntent. Eine bereits eingezogene Zahlung erfordert eine Erstattung.
- Nur vollständige Erstattungen sind vorgesehen. [SumUp](https://developer.sumup.com/api/transactions/refund/) erfordert den Abgleich eines Erstattungsereignisses mit dem vollen Betrag. Bei [Stripe](https://docs.stripe.com/api/refunds/create) zählt der bestätigte Erstattungsstatus. Bei fehlender Stripe-Erstattungs-ID sucht das Gateway im PaymentIntent nach der Vorgangskennung.

Die automatischen HTTP-Tests verwenden lokale Antworten. Vor dem produktiven Einsatz Kopplung, Bestätigung, Ablehnung, Abbruch, Netzunterbrechung und vollständige Erstattung mit dem konkreten Händlerkonto und Gerät abnehmen.
