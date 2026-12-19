const INVISIBLE = /[\p{White_Space}\p{Z}\p{Cc}\p{Cf}\p{Cs}\p{Co}\p{Cn}\p{M}\p{Default_Ignorable_Code_Point}\u2800]/u

/**
 * Prüft, ob eine Eingabe mindestens ein sichtbares Zeichen enthält.
 * Leerzeichen, Steuerzeichen, Formatzeichen (z. B. U+200B, U+FEFF, ZWJ)
 * und alleinstehende kombinierende Zeichen zählen nicht als sichtbar.
 */
export function hasVisibleContent(value: string): boolean {
  if (typeof value !== 'string') return false
  for (const character of value) {
    if (!INVISIBLE.test(character)) return true
  }
  return false
}

/**
 * Entfernt äußere Leerzeichen und liefert null, wenn kein sichtbarer Inhalt
 * übrig bleibt. Sichtbarer Text bleibt unverändert erhalten.
 */
export function trimVisibleText(value: string): string | null {
  if (typeof value !== 'string') return null
  const trimmed = value.trim()
  return hasVisibleContent(trimmed) ? trimmed : null
}
