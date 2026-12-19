/* global window, document, setTimeout, Event */
// Wird nur im isolierten Linux-Testprogramm geladen. Alle Eingaben laufen
// durch die produktiven Vue-Formulare und die regulären Tauri-Kommandos.
window.addEventListener('load', async () => {
  const wait = ms => new Promise(resolve => setTimeout(resolve, ms))
  const get = async (selector, predicate = () => true) => {
    for (let i = 0; i < 160; i++) {
      const node = document.querySelector(selector)
      if (node && !node.disabled && !node.closest('[inert]') && predicate(node)) return node
      await wait(50)
    }
    throw new Error(selector + ' ' + (document.querySelector('.fiscal-error')?.textContent ?? ''))
  }
  async function tap(selector) {
    const node = await get(selector)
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
  try {
    await tap('.nav-button.operations')
    await tap('.ops-tab--fiscal')
    if (window.innerWidth !== 940 || window.innerHeight !== 640) {
      throw new Error('Fenstergröße ' + window.innerWidth + ' × ' + window.innerHeight)
    }
    await fill('.business-form [autocomplete="organization"]', 'Teststand')
    await fill('.tax-input', 'ATU12345678')
    await fill('.business-form [autocomplete="street-address"]', 'Musterplatz 1, Wien')
    await fill('.register-input', 'TEST-01')
    await tap('.save-business')
    await tap('.check-signer')
    await tap('.create-aes')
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
    await tap('.result-ok')
    await fill('.checked-by', 'Test')
    await tap('.record-verification')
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
    document.title = 'RKSV-TEST-OK'
  } catch (problem) {
    document.title = 'RKSV-TEST-FEHLER ' + problem.message
  }
})
