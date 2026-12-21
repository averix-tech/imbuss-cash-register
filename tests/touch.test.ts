// @vitest-environment jsdom
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { nextTick } from 'vue'
import { afterEach, expect, it } from 'vitest'
import TouchInputHost from '../app/components/touch/TouchInputHost.vue'

afterEach(() => document.body.replaceChildren())
enableAutoUnmount(afterEach)

function tap(key: string) {
  const keys = Array.from(document.querySelectorAll<HTMLButtonElement>('.input-dock button'))
  const button = keys.find(b => b.textContent === key)
  expect(button).toBeDefined()
  button!.click()
}

it('schreibt in Passwort und PIN, beachtet Auswahl und Längenbegrenzung und schließt bei Fokusverlust', async () => {
  mount(TouchInputHost, { props: { mode: 'always' } })
  const field = document.createElement('input')
  field.type = 'password'
  document.body.append(field)
  field.focus()
  await nextTick()
  tap('Umschalt')
  await nextTick()
  tap('Ö')
  await nextTick()
  tap('ß')
  tap('←')
  tap('123 ?!')
  await nextTick()
  tap('!')
  expect(field.value).toBe('Ö!')
  field.blur()
  await nextTick()
  expect(document.querySelector('.input-dock')).toBeNull()
  field.inputMode = 'numeric'
  field.maxLength = 4
  field.focus()
  await nextTick()
  tap('C')
  tap('00')
  tap('00')
  tap('2')
  field.setSelectionRange(1, 2)
  tap('4')
  expect(field.value).toBe('0400')
})

it.each(['touch', 'pen', 'mouse'])('Automatik prüft den Eingabetyp %s', async pointerType => {
  const wrapper = mount(TouchInputHost)
  const field = document.createElement('textarea')
  document.body.append(field)
  field.dispatchEvent(Object.assign(new Event('pointerdown', { bubbles: true }), { pointerType }))
  field.focus()
  await nextTick()
  expect(!!document.querySelector('.keyboard')).toBe(pointerType !== 'mouse')
  await wrapper.setProps({ mode: 'off' })
  expect(document.querySelector('.input-dock')).toBeNull()
})

it.each([['date', '21122026', '2026-12-21'], ['time', '1337', '13:37']])('übernimmt vollständige %s-Werte', async (type, digits, expected) => {
  mount(TouchInputHost, { props: { mode: 'always' } })
  const field = document.createElement('input')
  field.type = type
  document.body.append(field)
  field.focus()
  await nextTick()
  for (const digit of digits) tap(digit)
  tap('Fertig')
  expect(field.value).toBe(expected)
})
