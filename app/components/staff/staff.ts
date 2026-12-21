import { status, type Entry, type TimeStorage } from './time'
import { computed, inject, provide, ref, type InjectionKey } from 'vue'

export type Employee = {
  id: string
  name: string
  role: 'leitung' | 'mitarbeiter'
  active: boolean
  hasPin: boolean
}
export type StaffStorage = {
  time?: TimeStorage
  list(): Promise<Employee[]>
  save(request: Omit<Employee, 'hasPin'> & { requestId: string, pin?: string }): Promise<void>
  verify(id: string, pin: string): Promise<void>
}

const key: InjectionKey<ReturnType<typeof provideStaff>> = Symbol('staff')
export function provideStaff(api?: StaffStorage) {
  const people = ref<Employee[]>([])
  const id = ref<string>()
  const operator = computed(() => people.value.find(p => p.active && p.id === id.value))
  const manager = computed(() => !people.value.length || operator.value?.role === 'leitung')
  const required = computed(() => people.value.length > 0 && !operator.value)
  const clock = ref<ReturnType<typeof status>>()
  const revision = ref(0)
  async function refresh() {
    const current = id.value
    if (!api?.time || !current) return
    clock.value = undefined
    try {
      const entries: Entry[] = await api.time.entries(current)
      if (current === id.value) clock.value = status(entries)
    } catch {
      clock.value = undefined
    } finally {
      revision.value++
    }
  }
  async function load() {
    if (api) people.value = await api.list()
  }
  async function choose(employee: Employee, pin: string) {
    if (!api) return
    await api.verify(employee.id, pin)
    id.value = employee.id
    await refresh()
  }
  const staff = { api, clock, refresh, revision, people, id, operator, manager, required, load, choose }
  provide(key, staff)
  return staff
}
export const useStaff = () => inject(key, null)
