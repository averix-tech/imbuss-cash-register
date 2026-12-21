export type Field = HTMLInputElement | HTMLTextAreaElement

/** Auch bei v-model bleibt das Eingabefeld die einzige Quelle für den Text. */
export function writeKey(field: Field, key: string) {
  if (field.disabled || field.readOnly || field.closest('[inert]')) return
  const value = field.value
  let start = field.selectionStart ?? value.length
  let end = field.selectionEnd ?? start
  let insert = key
  if (key === '←') {
    insert = ''
    if (start === end && start) start -= Array.from(value.slice(0, start)).at(-1)!.length
  } else if (key === 'Löschen') {
    start = 0
    end = value.length
    insert = ''
  }
  const next = value.slice(0, start) + insert + value.slice(end)
  if (field.maxLength >= 0 && next.length > field.maxLength) return
  const prototype = field instanceof HTMLInputElement ? HTMLInputElement.prototype : HTMLTextAreaElement.prototype
  Object.getOwnPropertyDescriptor(prototype, 'value')!.set!.call(field, next)
  if (field.selectionStart !== null) field.setSelectionRange(start + insert.length, start + insert.length)
  field.dispatchEvent(new Event('input', { bubbles: true }))
}
