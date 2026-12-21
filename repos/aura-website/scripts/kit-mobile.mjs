// After npm run build and npx playwright install chromium, run npm run test:mobile.
import assert from 'node:assert/strict'
import { chromium } from 'playwright'
import { preview } from 'vite'

const server = await preview({ preview: { host: '127.0.0.1', port: 0 } })
let browser
try {
  browser = await chromium.launch()
  const page = await browser.newPage({ viewport: { width: 360, height: 740 }, isMobile: true, hasTouch: true })
  await page.goto(new URL('/docs/ui-kit.html', server.resolvedUrls.local[0]).href)
  await page.evaluate(() => document.fonts.ready)
  const nav = page.locator('#contents')
  await nav.evaluate(el => { el.scrollTop = el.scrollHeight })
  assert.ok(await nav.evaluate(el => el.scrollTop > 0 && getComputedStyle(el).overflowY === 'auto'))

  async function follow(link, target) {
    const hash = await link.getAttribute('href')
    await link.tap()
    await page.waitForURL(url => url.hash === hash)
    const box = await target.boundingBox()
    assert.ok(box && box.y >= 0 && box.y + box.height <= 740, `${hash} destination off screen`)
  }

  for (const link of [nav.locator('a').last(), nav.locator('[href="#frame"]'), nav.locator('[href="#example"]')]) {
    const section = page.locator(await link.getAttribute('href'))
    await follow(link, section.locator('h2'))
    await follow(section.locator('[href="#contents"]'), nav)
  }

  const frames = await page.locator('.sp-window').all()
  assert.equal(frames.length, 2)
  for (const frame of frames) {
    const strip = await frame.locator('.sp-strip').boundingBox()
    const grid = await frame.locator('.sp-grid').boundingBox()
    assert.equal(strip.height, 34)
    assert.equal(grid.y - strip.y, 34)
    const scroll = frame.locator('..')
    await scroll.scrollIntoViewIfNeeded()
    await scroll.evaluate(el => { el.scrollLeft = el.scrollWidth })
    assert.ok(await scroll.evaluate(el => el.scrollLeft > 0 && getComputedStyle(el).overflowX === 'auto'))
    assert.ok(await page.evaluate(() => scrollX === 0 && document.documentElement.scrollWidth <= 360))
  }
} finally {
  await browser?.close()
  await server.close()
}
