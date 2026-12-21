// @vitest-environment jsdom
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it } from 'vitest'
import SetupGuide from '../app/components/setup/SetupGuide.vue'

enableAutoUnmount(afterEach)

const ALL = ['business', 'catalog', 'devices', 'shift', 'fiscal']

/** Neue Kassen starten im Demomodus; Echtbetrieb wird ausdrücklich gesetzt. */
function guide(completed: string[] = [], demo = true) {
  return mount(SetupGuide, { props: { completed, demo } })
}

describe('SetupGuide', () => {
  it('führt eine neue Kasse mit Willkommen beim ersten Schritt', () => {
    const view = guide()
    expect(view.get('h1').text()).toBe('Ersteinrichtung')
    expect(view.text()).toContain('0 von 5 Schritten erledigt')
    expect(view.text()).toContain('Willkommen!')
    expect(view.get('[aria-current=step]').attributes('data-step')).toBe('business')
    expect(view.get('h2').text()).toBe('Betriebsdaten und Belegkopf')
    expect(view.findAll('.sg-step').map(step => step.text())).toEqual([
      '1Betriebsdaten und BelegkopfAls Nächstes',
      '2Sortiment und KassentastenOffen',
      '3Drucker und KassenladeOffen',
      '4ProbelaufOffen',
      '5RKSV-InbetriebnahmeOffen',
    ])
  })

  it('setzt einen teilweise erledigten Stand beim nächsten offenen Schritt fort', () => {
    const view = guide(['catalog', 'business'])
    expect(view.text()).toContain('2 von 5 Schritten erledigt')
    expect(view.text()).not.toContain('Willkommen!')
    expect(view.get('[role=progressbar]').attributes('aria-valuenow')).toBe('2')
    expect(view.get('[aria-current=step]').attributes('data-step')).toBe('devices')
    expect(view.get('.sg-later').text()).toBe('Später fortsetzen')
    expect(view.get('[data-step=business]').text()).toContain('Erledigt')
  })

  it('ignoriert unbekannte und doppelte Einträge', () => {
    const view = guide(['business', 'business', 'backup', 'live', ''])
    expect(view.text()).toContain('1 von 5 Schritten erledigt')
    expect(view.get('[aria-current=step]').attributes('data-step')).toBe('catalog')
  })

  it.each([
    ['business', 'Belegkopf öffnen'],
    ['catalog', 'Artikelverwaltung öffnen'],
    ['devices', 'Gerätetest öffnen'],
    ['shift', 'Schicht öffnen'],
    ['fiscal', 'RKSV-Bereich öffnen'],
  ])('navigiert zum vorhandenen Bereich %s', async (id, label) => {
    const view = guide()
    await view.get(`[data-step=${id}]`).trigger('click')
    const go = view.get('.sg-go')
    expect(go.text()).toBe(label)
    await go.trigger('click')
    expect(view.emitted('navigate')).toEqual([[id]])
  })

  it('bietet erledigte Schritte zum erneuten Öffnen an', async () => {
    const view = guide(['business'])
    await view.get('[data-step=business]').trigger('click')
    expect(view.get('.sg-go').text()).toBe('Erneut öffnen')
    await view.get('.sg-go').trigger('click')
    expect(view.emitted('navigate')).toEqual([['business']])
  })

  it('erlaubt den direkten Einstieg zur Wiederherstellung auf einem Ersatzgerät', async () => {
    for (const completed of [[], ['business', 'catalog']]) {
      const view = guide(completed)
      await view.get('.sg-restore').trigger('click')
      expect(view.emitted('navigate')).toEqual([['backup']])
      view.unmount()
    }
  })

  it('lässt sich jederzeit unterbrechen', async () => {
    const view = guide()
    expect(view.get('.sg-later').text()).toBe('Schließen')
    await view.get('.sg-later').trigger('click')
    expect(view.emitted('dismiss')).toHaveLength(1)
    expect(view.emitted('navigate')).toBeUndefined()
  })

  it('folgt dem nächsten offenen Schritt, wenn der gewählte erledigt wird', async () => {
    const view = guide(['business'])
    expect(view.get('[aria-current=step]').attributes('data-step')).toBe('catalog')
    await view.setProps({ completed: ['business', 'catalog'] })
    expect(view.get('[aria-current=step]').attributes('data-step')).toBe('devices')
  })

  it('behält eine bewusste Auswahl, wenn ein anderer Schritt erledigt wird', async () => {
    const view = guide()
    await view.get('[data-step=fiscal]').trigger('click')
    await view.setProps({ completed: ['business'] })
    expect(view.get('[aria-current=step]').attributes('data-step')).toBe('fiscal')
  })

  it('schaltet auch bei vollständiger Checkliste keinen Echtbetrieb frei', async () => {
    const view = guide(ALL)
    expect(view.text()).toContain('5 von 5 Schritten erledigt')
    const lock = view.get('.sg-banner--lock')
    expect(lock.text()).toContain('Checkliste erledigt')
    expect(lock.text()).toContain('schaltet keinen Echtbetrieb frei')
    for (const button of view.findAll('button')) await button.trigger('click')
    const events = Object.keys(view.emitted())
      .filter(name => !['click'].includes(name))
    expect(events.sort()).toEqual(['dismiss', 'navigate'])
    const targets = (view.emitted('navigate') ?? []).map(([target]) => target)
    expect(targets.every(target => [...ALL, 'backup'].includes(target as string))).toBe(true)
  })

  it('weist auf jeder Stufe darauf hin, dass nur die RKSV-Prüfung freigibt', () => {
    expect(guide().get('.sg-banner--lock').text()).toContain('geprüftem Startbeleg')
    expect(guide(['business', 'fiscal']).get('.sg-banner--lock').text()).toContain('schaltet keinen Echtbetrieb frei')
  })

  it('erklärt die PIN-Einrichtung und beide optionalen Umgebungsvariablen', async () => {
    const view = guide([], false)
    await view.get('[data-step=fiscal]').trigger('click')
    expect(view.get('.sg-tasks').text()).toContain('PIN speichern und prüfen')
    expect(view.get('.sg-pin-info').text()).toContain('RKSV_CARD_PIN')
    expect(view.get('.sg-pin-info').text()).toContain('RKSV_READER')
  })

  it('kennzeichnet die Demokasse als Übungsbetrieb', async () => {
    const demo = guide([], true)
    expect(demo.get('.sg-banner--demo').text()).toContain('Übungsbelege')
    await demo.get('[data-step=fiscal]').trigger('click')
    expect(demo.get('.sg-note').text()).toContain('Demokasse wird nur geübt')

    const live = guide([], false)
    expect(live.find('.sg-banner--demo').exists()).toBe(false)
    await live.get('[data-step=fiscal]').trigger('click')
    expect(live.get('.sg-note').text()).toContain('Prüfung des Startbelegs')
  })

  it('führt eine produktive Kasse ohne lokalen Fortschritt nie zum Probelauf', async () => {
    const view = guide([], false)
    expect(view.text()).toContain('0 von 4 Schritten erledigt')
    expect(view.text()).toContain('In vier Schritten')
    expect(view.get('.sg-banner--live').text()).toContain('echter Umsatz')
    expect(view.get('[data-step=shift]').text()).toBe('4ProbelaufNur Demokasse')

    await view.get('[data-step=shift]').trigger('click')
    const note = view.get('.sg-note--live').text()
    expect(note).toContain('Kein Probelauf auf dieser Kasse')
    expect(note).toContain('echter Umsatz gebucht')
    expect(view.find('.sg-tasks').exists()).toBe(false)
    expect(view.text()).not.toContain('Bar, mit Karte und geteilt kassieren')
    expect(view.text()).not.toContain('Ablauf durchspielen')
    expect(view.text()).not.toContain('Schicht öffnen')
    expect(view.find('.sg-go').exists()).toBe(false)

    for (const button of view.findAll('button')) await button.trigger('click')
    const targets = (view.emitted('navigate') ?? []).map(([target]) => target)
    expect(targets).not.toContain('shift')
  })

  it('überspringt den Probelauf im Echtbetrieb beim nächsten Schritt und in der Vollständigkeit', async () => {
    const view = guide(['business', 'catalog', 'devices'], false)
    expect(view.get('[aria-current=step]').attributes('data-step')).toBe('fiscal')
    await view.setProps({ completed: ['business', 'catalog', 'devices', 'fiscal'] })
    expect(view.text()).toContain('4 von 4 Schritten erledigt')
    expect(view.get('.sg-banner--lock').text()).toContain('Checkliste erledigt')
    // Ein früher abgehakter Probelauf zählt im Echtbetrieb nicht mit.
    await view.setProps({ completed: ['shift'] })
    expect(view.text()).toContain('0 von 4 Schritten erledigt')
  })

  it('bietet den Probelauf wieder an, wenn die Kasse im Demomodus ist', async () => {
    const view = guide([], false)
    await view.get('[data-step=shift]').trigger('click')
    expect(view.find('.sg-go').exists()).toBe(false)
    await view.setProps({ demo: true })
    expect(view.get('.sg-go').text()).toBe('Schicht öffnen')
    await view.get('.sg-go').trigger('click')
    expect(view.emitted('navigate')).toEqual([['shift']])
  })

  it('nutzt nur echte Schaltflächen mit Beschriftung', () => {
    const view = guide(['business'])
    for (const button of view.findAll('button')) {
      expect(button.attributes('type')).toBe('button')
      expect(button.text().trim().length).toBeGreaterThan(0)
    }
  })
})
