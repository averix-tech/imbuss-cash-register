/* global window, document, setTimeout, Event */
// Wird nur im isolierten Linux-Testprogramm geladen. Alle Eingaben laufen
// durch die produktiven Vue-Formulare und die regulären Tauri-Kommandos.
window.addEventListener('load', async () => {
  const wait = ms => new Promise(resolve => setTimeout(resolve, ms))
  const get = async (selector, predicate = () => true) => {
    for (let i = 0; i < 400; i++) {
      const node = document.querySelector(selector)
      if (node && !node.disabled && !node.closest('[inert]') && predicate(node)) return node
      await wait(50)
    }
    // Sichtbare Fehler- und Sperrhinweise in die Meldung übernehmen.
    const hints = ['.gate [role=alert]', '.inspect-error', '.export-error', '.fiscal-error', '.receipt-blocked', '.ops-error', '.notice--error']
      .map(hint => document.querySelector(hint)?.textContent?.trim()).filter(Boolean)
    for (const paper of document.querySelectorAll('.special-paper')) {
      hints.push('Vorschau ' + paper.dataset.kind + (paper.closest('[inert]') ? ' (gesperrt)' : '') +
        (paper.querySelector('.fiscal-qr') ? ' mit QR' : ' ohne QR'))
    }
    throw new Error(selector + ' ' + hints.join(' | '))
  }
  async function tap(selector, predicate) {
    const node = await get(selector, predicate)
    node.scrollIntoView({ block: 'center' })
    node.focus()
    node.click()
    await wait(100)
  }
  async function fill(selector, value) {
    const node = await get(selector)
    node.value = value
    node.dispatchEvent(new Event('input', { bubbles: true }))
  }
  async function preview(kind) {
    await get('.special-paper[data-kind="' + kind + '"] .fiscal-qr')
    if (!document.querySelector('.ops-backdrop').inert) throw new Error('Vorschau nicht modal')
    if (kind === 'closing') {
      await wait(400)
      document.title = 'RKSV-VORSCHAU'
      await wait(500)
    }
    await tap('.receipt-dialog .receipt-secondary')
  }
  const gone = async selector => {
    for (let i = 0; i < 400; i++) {
      if (!document.querySelector(selector)) return
      await wait(50)
    }
    throw new Error(selector + ' bleibt sichtbar')
  }
  // Betrag „1.234,56“ aus einer Anzeige wie „1.234,56 €“.
  const euro = text => (text.replace(/\s/g, '').match(/-?[\d.]+,\d{2}/) || [''])[0]
  async function operations(tab) {
    if (!document.querySelector('.ops-dialog')) await tap('.nav-button.operations')
    await tap('.ops-tab--' + tab)
  }
  async function closeOperations() {
    await tap('.ops-head .icon-button')
    await gone('.ops-dialog')
  }
  // Barverkauf über Kasse, Zahlungsdialog und Abschluss; prüft Beleg und Signaturstatus.
  async function sell(product, signed) {
    if (product) await tap('.product-button[aria-label^="' + product + ' hinzufügen"]')
    await tap('.checkout-button', node => node.textContent.includes('Kassieren'))
    await tap('.dialog-card .quick-button', node => node.textContent.includes('Passend'))
    await tap('.dialog-actions .confirm-button')
    await tap('.settlement .settle')
    await gone('.settlement')
    const notice = await get('.sale-notice', node => /Verkauf|gebucht|gespeichert/.test(node.textContent) &&
      !node.textContent.includes('wird geprüft'))
    if (notice.textContent.includes('ohne Signatur') === signed) throw new Error('Signaturhinweis: ' + notice.textContent)
    await tap('.receipt-tools .options')
    await get('.receipt-dialog .fiscal-qr')
    const id = (await get('.receipt-dialog .fiscal-receipt-id')).textContent.trim()
    if (!!document.querySelector('.receipt-dialog .fiscal-outage') === signed) {
      throw new Error('Beleg ' + id + ': Ausfallvermerk ' + (signed ? 'auf signiertem Beleg' : 'fehlt'))
    }
    await tap('.receipt-dialog .receipt-icon-button')
    await gone('.receipt-dialog')
    return id
  }
  // Neue PIN-Sitzung, dieselbe simulierte Karte mit unverändertem Zertifikat.
  async function endPinSession() {
    document.title = 'PIN-SITZUNGSENDE'
    await get('title', el => el.textContent === 'PIN-SITZUNG-OK')
  }
  async function reenterPin(next) {
    await get('.card-pin-missing')
    const input = await get('.card-pin-input')
    if (input.value) throw new Error('PIN-Feld vorbelegt')
    await fill('.card-pin-input', '805917')
    await tap('.save-card-pin')
    await get(next)
    if (input.value) throw new Error('PIN-Feld nicht geleert')
  }
  async function connectCard(connected) {
    document.title = connected ? 'KARTE-EIN' : 'KARTE-AUS'
    await get('title', el => el.textContent === 'KARTENWECHSEL-OK')
  }
  // Vollständige lokale Schicht: Eröffnung, signierter Verkauf, erfasster
  // Ausfall des Signaturgeräts mit Verkauf ohne Signatur, Wiederkehr mit
  // Sammelbeleg, weiterer Verkauf, Tagesbericht und Abschluss ohne Differenz.
  async function shift() {
    await operations('shift')
    await tap('.open-terminal')
    const terminal = '[aria-labelledby="terminal-title"]'
    const choices = terminal + ' .choices'
    await get(choices + ' button[aria-pressed=true]', el => el.textContent === 'Manuell')
    if (document.querySelectorAll(choices + ' button').length !== 5) throw new Error('Zahlungsanbieter fehlen')
    await tap(choices + ' button:nth-child(3)')
    await tap(terminal + ' summary')
    await wait(300)
    const panel = await get(terminal)
    if (panel.scrollWidth > panel.clientWidth || panel.querySelector('.body').scrollWidth > panel.querySelector('.body').clientWidth
      || panel.getBoundingClientRect().bottom > window.innerHeight) throw new Error('Kartenterminal passt nicht ins Fenster')
    document.title = 'TERMINAL-VORSCHAU'
    await wait(500)
    await tap(terminal + ' header button')
    await gone(terminal)
    await operations('shift')
    await fill('.opening-input', '100,00')
    await tap('.open-button')
    await get('.start-close')
    await operations('movement')
    for (const [kind, amount, balance] of [['deposit', '20,00', '120,00'], ['withdrawal', '7,50', '112,50']]) {
      await tap('.kind-' + kind)
      await fill('.movement-amount', amount)
      await tap('.presets .chip')
      await tap('.movement-submit')
      await get('.bal-expected', el => euro(el.textContent) === balance)
    }
    await endPinSession()
    await closeOperations()
    await get('.mode-badge', el => el.textContent === 'Karten-PIN fehlt')
    await get('.open-card-pin')
    await tap('.product-button[aria-label^="Bosna hinzufügen"]')
    await wait(400)
    document.title = 'PIN-FEHLT-VORSCHAU'
    await wait(500)
    await tap('.checkout-button')
    await get('.fiscal-badge', el => el.textContent.includes('Karten-PIN fehlt'))
    if (document.querySelector('#payment-dialog-title')) throw new Error('Zahlung ohne PIN geöffnet')
    await reenterPin('.card-pin-session')
    await closeOperations()
    await get('.mode-badge', el => el.textContent === 'RKSV aktiv')
    // Bestellung von vor der PIN-Eingabe signiert abschließen.
    const first = await sell(null, true)
    await connectCard(false)
    const unsigned = await sell('Bosna', false)
    await get('.fiscal-alert-open')
    await connectCard(true)
    await operations('fiscal')
    if ((await get('.outage-card .outage-count')).textContent.trim() !== '1') throw new Error('Ausfallzähler')
    await tap('.outage-card .recover')
    await preview('recovery')
    await gone('.outage-card')
    await closeOperations()
    const last = await sell('Bosna', true)
    if (new Set([first, unsigned, last]).size !== 3) throw new Error('Belegnummern ' + [first, unsigned, last])
    await operations('report')
    const sales = await get('.kpi-sales', node => euro(node.textContent) === '14,70')
    await get('.report-panel .check--ok')
    if (!sales) throw new Error('Tagesbericht')
    await get('.report-panel .movements-table', el => {
      const rows = el.querySelectorAll('tbody tr')
      return rows.length === 3 && rows[0].textContent.includes('Anfangsbestand')
        && euro(rows[0].querySelector('.num').textContent) === '100,00'
        && rows[1].textContent.includes('Einlage') && rows[2].textContent.includes('Entnahme')
    })
    const copies = document.querySelectorAll('.report-copy')
    if (copies.length !== 3) throw new Error('Falsche Beleganzahl')
    await tap('.receipts-table tbody tr:first-child .report-copy')
    await get('.receipt-dialog .receipt-copy', el => el.textContent === 'KOPIE')
    await get('.receipt-dialog .fiscal-receipt-id', el => el.textContent.trim() === first)
    if (!document.querySelector('.ops-backdrop').inert) throw new Error('Bericht während Nachdruck bedienbar')
    await tap('.receipt-dialog .receipt-icon-button')
    await gone('.receipt-dialog')
    await get('.report-panel .check--ok')
    document.querySelector('#report-receipts').parentElement.scrollIntoView({ block: 'start' })
    await wait(400)
    document.title = 'BERICHT-VORSCHAU'
    await wait(500)
    await tap('.export-csv')
    await get('.ops-notice', el => el.textContent.includes('CSV gespeichert'))
    await operations('shift')
    const expected = euro((await get('.bal-expected')).textContent)
    if (expected !== '127,20') throw new Error('Sollbestand ' + expected)
    await tap('.start-close')
    await fill('.counted-input', expected)
    await tap('.confirm-check input')
    await tap('.confirm-close')
    await get('.opening-input')
    await gone('.start-close')
    await operations('fiscal')
  }
  const { file, qr } = window.testBackup
  const phrase = 'Schicht-Test-987'
  try {
    await get('.setup-guide')
    if (qr) {
      // Zweiter Start mit eigenem, unbenutztem Datenverzeichnis.
      await tap('.sg-restore')
      await fill('.inspect-path', file + '.defekt')
      await fill('.inspect-password', phrase)
      await tap('.inspect-button')
      await get('.inspect-error', el => el.textContent.includes('beschädigt'))
      if (document.querySelector('.restore-button') || document.querySelector('.inspect-password').value) {
        throw new Error('Beschädigte Datei zur Übernahme angeboten oder Passwort behalten')
      }
      await fill('.inspect-path', file)
      await fill('.inspect-password', phrase)
      await tap('.inspect-button')
      await get('.sum-receipt', el => el.textContent === '8')
      await tap('.restore-ack')
      await tap('.restore-button')
      await tap('.restore-confirm-button')
      await fill('.gate textarea', 'falscher Beleg')
      await tap('.gate input')
      await tap('.gate button')
      await get('.gate [role=alert]', el => el.textContent.includes('nicht enthalten'))
      await fill('.gate textarea', qr)
      await tap('.gate input')
      await tap('.gate button')
      await get('.sale-notice', el => el.textContent.includes('Verkauf Nr. 3'))
      await tap('.checkout-button')
      await operations('report')
      await get('.kpi-sales', node => euro(node.textContent) === '14,70')
      await get('.report-panel .check--ok')
      await operations('fiscal')
      await get('.fiscal-badge', el => el.textContent.includes('Außer Betrieb'))
      document.title = 'RKSV-TEST-OK'
      return
    }
    // Auf Linux muss der registrierte Gerätebefehl eine verständliche
    // Plattformmeldung liefern und darf keinen Erfolg vortäuschen.
    await tap('[data-step=devices]')
    await tap('.sg-go')
    await get('.devices .dv-alert', node => node.textContent.includes('nur unter Windows'))
    await tap('.devices-layer header button')
    await tap('[data-step=business]')
    await tap('.sg-go')
    await fill('.profile input', 'Teststand')
    await tap('.profile button')
    await get('.ops-notice', node => node.textContent.includes('Belegkopf'))
    await closeOperations()
    await get('[data-step=business]', node => node.textContent.includes('Erledigt'))
    await tap('[data-step=fiscal]')
    await tap('.sg-go')
    await get('.ops-dialog')
    if (window.innerWidth !== 940 || window.innerHeight !== 640) {
      throw new Error('Fenstergröße ' + window.innerWidth + ' × ' + window.innerHeight)
    }
    await fill('.business-form [autocomplete="organization"]', 'Teststand')
    await fill('.tax-input', 'ATU12345678')
    await fill('.business-form [autocomplete="street-address"]', 'Musterplatz 1, Wien')
    await fill('.register-input', 'TEST-01')
    await tap('.save-business')
    await get('.card-pin-missing')
    const pinField = await get('.card-pin-input')
    if (pinField.type !== 'password' || pinField.value) throw new Error('PIN-Feld nicht leer und maskiert')
    await fill('.card-pin-input', '781036')
    await tap('.save-card-pin')
    await get('.fiscal-error', el => el.textContent.includes('2 Versuche'))
    if (pinField.value) throw new Error('Fehleingabe nicht entfernt')
    await tap('.reload-status')
    await fill('.card-pin-input', '805917')
    await tap('.save-card-pin')
    await get('.card-pin-ok')
    if (pinField.value || /805917|781036/.test(JSON.stringify([window.localStorage, window.sessionStorage, document.cookie, document.body.innerText]))) {
      throw new Error('PIN im Browser verblieben')
    }
    await get('.fiscal-notice', el => el.textContent.includes('Signaturgerät prüfen'))
    await wait(700)
    const area = (await get('.ops-body')).getBoundingClientRect()
    const check = (await get('.check-signer')).getBoundingClientRect()
    if (check.top < area.top - 1 || check.bottom > area.bottom + 1) throw new Error('Signaturgerät prüfen nicht sichtbar')
    document.title = 'PIN-VORSCHAU'
    await wait(500)
    await tap('.check-signer')
    await tap('.create-aes')
    await get('.create-start')
    await endPinSession()
    await tap('.reload-status')
    await get('.pin-reentry')
    if (document.querySelector('.create-start')) throw new Error('Startbeleg ohne PIN angeboten')
    await reenterPin('.create-start')
    await tap('.create-start')
    await preview('start')
    await tap('.reveal-key')
    const keyRow = await get('.key-row')
    const hide = await get('.hide-key')
    if (keyRow.scrollWidth > keyRow.clientWidth + 1 || hide.scrollWidth > hide.clientWidth + 1) {
      throw new Error('Registrierungsdaten zu breit')
    }
    await tap('.hide-key')
    await tap('.confirm-signer')
    await tap('.confirm-register')
    await tap('.confirm-registration')
    await get('.result-ok')
    await endPinSession()
    await tap('.reload-status')
    await get('.pin-reentry')
    if (document.querySelector('.result-ok, .check-signer')) throw new Error('Registrierte Karte nicht gesperrt')
    await reenterPin('.result-ok')
    await tap('.result-ok')
    await fill('.checked-by', 'Test')
    await tap('.record-verification')
    await get('.fiscal-badge', el => el.textContent.includes('Produktivbetrieb'))
    await tap('.open-guide')
    await tap('[data-step=shift]')
    await get('.sg-note--live')
    if (document.querySelector('.sg-go')) throw new Error('Probelauf im Echtbetrieb möglich')
    await wait(400)
    document.title = 'RKSV-VORSCHAU'
    await wait(500)
    await tap('.sg-later')
    await shift()
    // Ein abgelehnter Abschluss muss auch nach dem Scrollen im Blick bleiben.
    const month = new Intl.DateTimeFormat('en', { timeZone: 'Europe/Vienna', month: 'numeric' }).format(new Date())
    await tap(month === '12' ? '.special-monthly' : '.special-annual')
    const box = await get('.fiscal-error', node => node === document.activeElement)
    await wait(700)
    const panel = document.querySelector('.ops-body').getBoundingClientRect()
    const alert = box.getBoundingClientRect()
    if (alert.top < panel.top - 1 || alert.bottom > panel.bottom + 1) throw new Error('Fehlermeldung außerhalb des Sichtbereichs')
    await tap('.special-training')
    await preview('training')
    if (!document.activeElement.closest('.ops-dialog')) throw new Error('Fokus nach Vorschau verloren')
    await tap('.special-zero')
    await preview('zero')
    await tap('.decommission summary')
    await fill('.confirm-close-id', 'TEST-01')
    await tap('.close-register')
    await preview('closing')
    await tap('.export-dep')
    await get('.dep-result.check--ok')
    await get('.fiscal-badge', el => el.textContent.includes('Außer Betrieb'))
    await operations('backup')
    await fill('.export-path', file)
    await fill('.export-password', phrase)
    await fill('.export-confirm', phrase)
    await tap('.export-button')
    await tap('.inspect-exported')
    await fill('.inspect-password', phrase)
    await tap('.inspect-button')
    await get('.sum-receipt', el => el.textContent === '8')
    if (document.querySelector('.ops-tabs').scrollWidth > document.querySelector('.ops-tabs').clientWidth + 1) {
      throw new Error('Bereichswechsel zu breit')
    }
    await wait(400)
    document.title = 'SICHERUNG-VORSCHAU'
    await wait(500)
    document.title = 'RKSV-TEST-OK'
  } catch (problem) {
    // Mit RKSV_SCREENSHOT legt das Testprogramm ein Bild des Fehlerzustands ab.
    document.title = 'RKSV-VORSCHAU'
    await wait(500)
    const visible = (document.querySelector('.ops-body') ?? document.body).innerText.replace(/\s+/g, ' ').slice(0, 400)
    document.title = 'RKSV-TEST-FEHLER ' + problem.message + ' · Ansicht: ' + visible
  }
})
