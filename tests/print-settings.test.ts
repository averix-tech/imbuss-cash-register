// @vitest-environment jsdom
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { afterEach, expect, it } from 'vitest'
import PrintSettings from '../app/components/receipts/PrintSettings.vue'

enableAutoUnmount(afterEach)

it.each(['byMethod', 'fromAmount'])('erklärt die ausgeblendete Druckregel %s und behält die Korrektur', async rule => {
  const wrapper = mount(PrintSettings, { props: { settings: { keyboard: 'auto' }, busy: false } })
  const output = wrapper.get('select')
  await output.setValue('direct')
  await wrapper.findAll('select')[1]!.setValue(rule)
  if (rule === 'fromAmount') await wrapper.get('input').setValue('x')
  await output.setValue('dialog')
  expect(wrapper.get('[role=alert]').text()).toContain('Direkt (Windows)')
  expect(wrapper.get('button').element.disabled).toBe(true)
  await wrapper.get('form').trigger('submit')
  expect(wrapper.emitted('save')).toBeUndefined()

  await output.setValue('direct')
  if (rule === 'byMethod') await wrapper.get('input[type=checkbox]').setValue(true)
  else await wrapper.get('input').setValue('12,50')
  await output.setValue('dialog')
  expect(wrapper.find('[role=alert]').exists()).toBe(false)
  expect(wrapper.get('button').element.disabled).toBe(false)
  await wrapper.get('form').trigger('submit')
  expect(wrapper.emitted('save')?.[0]?.[0]).toMatchObject({
    receiptPrint: 'dialog', automatic: rule,
    ...(rule === 'byMethod' ? { cash: true } : { minCents: 1250 }),
  })
})
