/* global process, console, URL, document, getComputedStyle */
import { chromium } from 'playwright-core'
import { build } from 'vite'
import { readFileSync, mkdirSync, existsSync } from 'node:fs'
import { resolve, join } from 'node:path'
import { execFileSync } from 'node:child_process'
import { scenarios } from './scenarios.mjs'

const dir = resolve(process.argv[2])
if (dir.startsWith(process.cwd() + '/') || dir === process.cwd()) throw Error('Use an external output directory')
mkdirSync(dir, { recursive: true })
const spec = readFileSync('docs/bedienelemente.md', 'utf8')
const wide = new Set([...spec.matchAll(/^\| (\w\d\d) ★/gm)].map((m) => m[1]))
const [{ output }] = await build({
  configFile: false,
  logLevel: 'error',
  publicDir: false,
  build: { write: false, lib: { entry: 'tests/desktop/capture/fixture.js', formats: ['iife'], name: 'Fixture' } },
})
const full = readFileSync('src-tauri/src/checkout.rs', 'utf8').match(/pub const FULL: &str = (".*?");/)[1]
const browser = await chromium.launch({
  args: ['--lang=de-AT'],
  env: { ...process.env, LANG: 'de_AT.UTF-8', LANGUAGE: 'de', LC_ALL: 'de_AT.UTF-8' },
  executablePath: process.env.CHROMIUM || execFileSync('which', ['chromium'], { encoding: 'utf8' }).trim(),
})

async function capture(width) {
  const height = width === 940 ? 640 : 768
  const p = await browser.newPage({
    viewport: { width, height },
    deviceScaleFactor: 1,
    locale: 'de-AT',
    timezoneId: 'Europe/Vienna',
    colorScheme: 'light',
    hasTouch: true,
  })
  const errors = []
  p.setDefaultTimeout(8000)
  p.on('pageerror', (e) => errors.push(e.message))
  p.on('console', (m) => {
    if (m.type() === 'error') errors.push(m.text())
  })
  const root = resolve('.output/public')
  await p.route('**/*', (route) => {
    const url = new URL(route.request().url())
    const file = join(root, url.pathname === '/' ? 'index.html' : url.pathname)
    if (url.origin !== 'http://127.0.0.1' || !file.startsWith(root + '/') || !existsSync(file))
      return route.abort()
    return route.fulfill({ path: file })
  })
  await p.clock.setFixedTime(new Date('2026-12-22T11:00:00Z'))
  await p.addInitScript({ content: 'window.fullMessage=' + full + ';' + output[0].code })
  const loc = (s) => (typeof s === 'string' ? p.locator(s) : s)
  const click = (s) => loc(s).click()
  const fill = (s, v) => loc(s).fill(v)
  const button = (name) => p.getByRole('button', { name, exact: true })
  const press = (name) => button(name).click()
  const tab = (name) => click('.ops-tab--' + name)
  const show = (s) => loc(s).evaluate((el) => el.scrollIntoView({ block: 'start' }))
  async function focus(s) {
    await loc(s).focus()
    await p.keyboard.press('Shift+Tab')
    await p.keyboard.press('Tab')
    if (!(await loc(s).evaluate((el) => el.matches(':focus-visible')))) throw Error('No keyboard focus on ' + s)
  }
  async function start(mode = 'open', selectOperator = true) {
    await p.goto('http://127.0.0.1/?' + mode)
    await p
      .locator(mode === 'hold' ? '.gate form' : '.product-button')
      .first()
      .waitFor()
    if (selectOperator && ['team', 'staff', 'full', 'print'].includes(mode)) {
      await click('.topbar .operator')
      await press('Anton')
    }
  }
  async function shot(id, check) {
    if (width === 1366 && !wide.has(id)) return
    if (check) await p.getByText(check, { exact: false }).last().waitFor({ state: 'attached' })
    await p.locator('.tap-shield').waitFor({ state: 'hidden' })
    if (!['I06', 'S02'].includes(id)) await p.mouse.move(1, 1)
    await p.evaluate(() => document.fonts.ready)
    await p.waitForTimeout(170)
    if (id.startsWith('B') && (await p.locator('.check--fail').count()))
      throw Error(await p.locator('.check--fail').innerText())
    if (errors.length) throw Error(errors.join('\n'))
    const base = join(dir, id + '-' + width + 'x' + height)
    await p.screenshot({ path: base + '.png' })
    console.log(width, id)
    // Only advance visible scroll areas, keeping headers and actions in place.
    const areas = await p.evaluateHandle(() =>
      Array.from(document.querySelectorAll('*'))
        .filter((el) => {
          if (
            !el.clientHeight ||
            el.scrollHeight - el.clientHeight < 3 ||
            !/auto|scroll/.test(getComputedStyle(el).overflowY)
          )
            return false
          const { x, y, width, height } = el.getBoundingClientRect()
          return el.contains(document.elementFromPoint(x + width / 2, y + height / 2))
        })
        .map((el) => ({ el, top: el.scrollTop })),
    )
    for (const [sign, suffix] of [
      [-1, 'oben'],
      [1, 'unten'],
    ]) {
      const pages = await areas.evaluate(
        (list, sign) =>
          Math.max(
            0,
            ...list.map(({ el, top }) =>
              Math.ceil(
                ((sign < 0 ? top : el.scrollHeight - el.clientHeight - top) - 2) / (el.clientHeight * 0.9),
              ),
            ),
          ),
        sign,
      )
      for (let i = 1; i <= pages; i++) {
        await areas.evaluate(
          (list, [i, sign]) => {
            for (const { el, top } of list) el.scrollTop = top + i * sign * el.clientHeight * 0.9
          },
          [i, sign],
        )
        await p.screenshot({ path: base + '-' + suffix + (i === pages ? '' : i) + '.png' })
      }
    }
    await areas.evaluate((list) => {
      for (const { el, top } of list) el.scrollTop = top
    })
    await areas.dispose()
  }
  const groups = scenarios({ p, width, loc, click, fill, button, press, tab, show, focus, start, shot })
  for (const [group, run] of Object.entries(groups)) {
    if (process.argv.length > 3 && !process.argv.slice(3).includes(group)) continue
    errors.length = 0
    try {
      await run()
    } catch (e) {
      console.error(width, group, errors, e.stack, (await p.locator('body').innerText()).slice(-800))
      process.exitCode = 1
    }
  }
  await p.close()
}
try {
  await Promise.all((process.env.WIDTH ? [Number(process.env.WIDTH)] : [940, 1024, 1366]).map(capture))
} finally {
  await browser.close()
}
