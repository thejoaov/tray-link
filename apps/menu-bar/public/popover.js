;(() => {
  const { core, event } = window.__TAURI__
  const popover = document.querySelector('#popover')
  const toolbar = document.querySelector('#toolbar')
  const list = document.querySelector('#project-list')
  const footer = document.querySelector('#footer')
  const search = document.querySelector('#project-search')
  const clear = document.querySelector('#clear-search')
  const error = document.querySelector('#popover-error')
  const order = ['manual', 'alphaAsc', 'alphaDesc', 'dateAsc', 'dateDesc']
  const state = {
    sort: order[0],
    search: '',
    locale: new Intl.Collator().resolvedOptions().locale,
    menu: null,
    defaults: false,
  }
  const regions = new WeakMap()
  let generation = 0

  const report = (failure) => {
    error.textContent = String(failure)
    error.hidden = false
  }

  const replace = (region, html) => {
    if (regions.get(region) === html) return
    const active = document.activeElement
    const action = region === toolbar && region.contains(active) ? active.dataset.action : undefined
    const tagForm = region === list ? region.querySelector('.tag-form:not([hidden])') : null
    const draft = tagForm && {
      project: tagForm.dataset.project,
      name: tagForm.elements.name.value,
      color: tagForm.elements.color.value,
      field: tagForm.contains(active) ? active.name : undefined,
      selection: tagForm.contains(active) ? [active.selectionStart, active.selectionEnd] : null,
    }
    region.innerHTML = html
    regions.set(region, html)
    if (action) region.querySelector(`[data-action="${action}"]`)?.focus({ preventScroll: true })
    if (draft) {
      const nextForm = region.querySelector('.tag-form')
      if (nextForm?.dataset.project !== draft.project) return
      nextForm.hidden = false
      nextForm.elements.name.value = draft.name
      selectColor(nextForm, draft.color)
      if (draft.field) {
        const field = nextForm.elements.namedItem(draft.field)
        field?.focus({ preventScroll: true })
        if (draft.selection?.every(Number.isInteger)) field?.setSelectionRange(...draft.selection)
      }
    }
  }

  function selectColor(form, color) {
    form.elements.color.value = color
    for (const swatch of form.querySelectorAll('[data-color]')) {
      swatch.setAttribute('aria-pressed', String(swatch.dataset.color === color))
    }
  }

  async function refresh() {
    const request = ++generation
    try {
      const view = await core.invoke('popover_view', { state: { ...state } })
      if (request !== generation) return
      document.documentElement.lang = view.locale
      document.title = 'Tray Link'
      search.placeholder = view.placeholder
      search.setAttribute('aria-label', view.placeholder)
      clear.setAttribute('aria-label', view.clearLabel)
      replace(toolbar, view.toolbar)
      replace(list, view.list)
      replace(footer, view.footer)
    } catch (failure) {
      if (request === generation) report(failure)
    }
  }

  async function apply(action) {
    error.hidden = true
    try {
      await core.invoke('popover_action', { action })
    } catch (failure) {
      report(failure)
    }
    await refresh()
  }

  const searchChanged = () => {
    state.search = search.value
    clear.hidden = !search.value
    list.scrollTop = 0
    void refresh()
  }

  search.addEventListener('input', searchChanged)
  clear.addEventListener('click', () => {
    search.value = ''
    searchChanged()
    search.focus()
  })

  document.addEventListener('click', ({ target }) => {
    const localButton = target.closest('button[data-local]')
    if (localButton) {
      const form = localButton.closest('.context-menu').querySelector('.tag-form')
      if (localButton.dataset.local === 'edit-tag') {
        form.hidden = !form.hidden
        if (!form.hidden) form.elements.name.focus()
      } else {
        selectColor(form, localButton.dataset.color)
      }
      return
    }

    const button = target.closest('button[data-action]')
    if (!button) return
    const { action: type, id, kind, command, tag, favorite, section } = button.dataset
    switch (type) {
      case 'sort':
        state.sort = order[(order.indexOf(state.sort) + 1) % order.length]
        state.menu = null
        void refresh()
        return
      case 'group':
        state.menu = null
        break
      case 'menu': {
        const row = button.closest('[data-row]').dataset.row
        state.menu = state.menu === row ? null : row
        state.defaults = false
        void refresh()
        return
      }
      case 'defaults':
        state.defaults = !state.defaults
        void refresh()
        return
      case 'collapse':
        void apply({ type, section, collapsed: button.getAttribute('aria-expanded') === 'true' })
        return
      case 'launch':
        if (command) state.menu = null
        break
    }
    void apply({ type, id, kind, command, tag, favorite: favorite === 'true' })
  })

  document.addEventListener('submit', (event) => {
    if (!event.target.matches('.tag-form')) return
    event.preventDefault()
    const form = event.target
    const name = form.elements.name.value.trim()
    const color = form.elements.color.value.trim()
    if (!name) {
      form.elements.name.focus()
      return
    }
    if ((!color.startsWith('#') && !color.startsWith('rgb')) || !CSS.supports('color', color)) {
      form.elements.color.focus()
      return
    }
    form.hidden = true
    void apply({ type: 'tag', id: form.dataset.project, tag: `${name}||${color}` })
  })

  let drag
  let dragFrame
  const finishDrag = (commit) => {
    if (!drag) return
    cancelAnimationFrame(dragFrame)
    const { id, target, before, pointer, handle } = drag
    drag = undefined
    if (handle.hasPointerCapture(pointer)) handle.releasePointerCapture(pointer)
    list.querySelector('.dragging')?.classList.remove('dragging')
    list.querySelector('.insert-before,.insert-after')?.classList.remove('insert-before', 'insert-after')
    if (commit && target && id !== target) void apply({ type: 'move', id, relativeTo: target, before })
  }

  const updateDrag = () => {
    if (!drag) return
    const bounds = list.getBoundingClientRect()
    if (drag.y < bounds.top + 48) list.scrollTop -= 18
    else if (drag.y > bounds.bottom - 48) list.scrollTop += 18
    const y = Math.max(bounds.top + 2, Math.min(bounds.bottom - 2, drag.y))
    const row = document.elementFromPoint(drag.x, y)?.closest('[data-project-id]')
    const previous = list.querySelector('.insert-before,.insert-after')
    previous?.classList.remove('insert-before', 'insert-after')
    if (row && row.dataset.projectId !== drag.id) {
      const bounds = row.getBoundingClientRect()
      drag.before = y < bounds.top + bounds.height / 2
      drag.target = row.dataset.projectId
      row.classList.add(drag.before ? 'insert-before' : 'insert-after')
    } else {
      drag.target = undefined
    }
    dragFrame = requestAnimationFrame(updateDrag)
  }

  list.addEventListener('pointerdown', (event) => {
    const handle = event.target.closest('[data-drag]')
    if (!handle || event.button !== 0) return
    finishDrag(false)
    handle.setPointerCapture(event.pointerId)
    drag = { handle, pointer: event.pointerId, id: handle.dataset.drag, startY: event.clientY }
  })
  list.addEventListener('pointermove', (event) => {
    if (drag?.pointer !== event.pointerId) return
    drag.x = event.clientX
    drag.y = event.clientY
    if (drag.active || Math.abs(drag.y - drag.startY) < 6) return
    drag.active = true
    drag.handle.closest('.project').classList.add('dragging')
    updateDrag()
  })
  list.addEventListener('pointerup', (event) => {
    if (drag?.pointer === event.pointerId) finishDrag(true)
  })
  list.addEventListener('lostpointercapture', () => finishDrag(false))
  list.addEventListener('pointercancel', () => finishDrag(false))

  let previousHeight = 0
  async function resize(screenHeight = window.screen.height) {
    const content = Math.max(280, screenHeight * 0.75)
    document.documentElement.style.setProperty('--content-height', `${content}px`)
    const height = Math.round(popover.getBoundingClientRect().height)
    if (height === previousHeight) return
    previousHeight = height
    await core.invoke('invoke_desktop', {
      module: 'AutoResizerRootViewManager',
      method: 'setPopoverSize',
      args: [380, height],
    })
  }

  document.addEventListener('keydown', (event) => {
    if (event.key.toLowerCase() === 'q' && (event.metaKey || event.ctrlKey)) {
      event.preventDefault()
      void apply({ type: 'quit' })
    }
  })

  async function boot() {
    await Promise.all([
      event.listen('projectRemoved', () => {
        state.menu = null
        void refresh()
      }),
      event.listen('popoverDataChanged', () => void refresh()),
      event.listen('preferencesChanged', () => void refresh()),
      event.listen('popoverFocused', ({ payload }) => {
        search.value = ''
        searchChanged()
        if (popover.dataset.platform !== 'linux') {
          search.focus({ preventScroll: true })
        }
        resize(payload?.screenSize?.height).catch(report)
      }),
    ])
    await Promise.all([refresh(), resize()])
    await core.invoke('popover_action', { action: { type: 'show' } })
    if (document.documentElement.dataset.trayPopoverMaterial === 'macos') {
      setTimeout(() => void checkRelease().catch(console.warn), 4000)
    }
    const url =
      'https://raw.githubusercontent.com/thejoaov/tray-link/main/packages/tray-shared/src/constants/supported-tool-catalog.json'
    try {
      const response = await fetch(url, { cache: 'no-store', headers: { Accept: 'application/json' } })
      if (response.ok) {
        const catalog = await response.json()
        await core.invoke('popover_action', { action: { type: 'cacheTools', catalog } })
        await refresh()
      }
    } catch {
      // The desktop uses the locally saved or bundled catalog when offline.
    }
  }
  async function checkRelease() {
    let release = null
    try {
      const response = await fetch('https://api.github.com/repos/thejoaov/tray-link/releases/latest', {
        headers: { Accept: 'application/vnd.github+json' },
      })
      if (response.ok) release = await response.json()
    } catch {
      // Keep the previous release details when offline.
    }
    await core.invoke('popover_action', { action: { type: 'cacheRelease', release } })
  }
  boot().catch(report)
})()
