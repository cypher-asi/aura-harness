// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it, vi } from 'vitest'
import { kitHead, renderKit } from '../entry-server'
import { chapters, markdown, json, tokens } from './data'
import { Kit } from './Kit'

it('prerenders every chapter with a working index and complete handoff', () => {
  const page = document.createElement('div')
  page.innerHTML = renderKit()
  expect(kitHead()).toContain('/docs/ui-kit')
  for (const chapter of chapters) {
    expect(page.querySelectorAll(`#${chapter.id}`)).toHaveLength(1)
    expect(page.querySelector(`nav a[href="#${chapter.id}"]`)).not.toBeNull()
    for (const [, rule] of chapter.rows) expect(markdown).toContain(rule)
  }
  expect(markdown).toContain('Strip height = p + round(h × 14/9)')
  expect(JSON.parse(json).layout.stripHeightPxAt1x).toBe(34)
  expect(markdown).toContain(json)
  expect(JSON.parse(json)).toEqual(tokens)
  expect(page.querySelectorAll('a[download]')).toHaveLength(2)
})

it('copies exact exports and offers downloads when clipboard access fails', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  const write = vi.spyOn(navigator.clipboard, 'writeText').mockResolvedValue(undefined)
  const page = document.createElement('div')
  const root = createRoot(page)
  try {
    act(() => root.render(<Kit />))
    const [md, data] = page.querySelectorAll('button')
    await act(async () => md.click())
    expect(write).toHaveBeenCalledWith(markdown)
    await act(async () => data.click())
    expect(write).toHaveBeenCalledWith(json)
    write.mockRejectedValueOnce(new Error('Denied'))
    await act(async () => data.click())
    expect(page.querySelector('[role=status]')?.textContent).toContain('Download JSON')
  } finally {
    act(() => root.unmount())
    write.mockRestore()
    vi.unstubAllGlobals()
  }
})
