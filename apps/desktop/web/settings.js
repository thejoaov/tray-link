;(() => {
  const { core, event } = window.__TAURI__
  const navigation = document.querySelector('#settings-navigation')
  const content = document.querySelector('#settings-content')
  const settings = document.querySelector('#settings-pages')
  const status = document.querySelector('#status')
  let activePage = 'general'
  let version = 0
  let pending = false
  let drag
  let refreshAfterDrag = false
  let savedFavoriteOrder = []
  let pageRefresh = Promise.resolve()
  let updateRequest = 0
  const removedFavorites = new Set()

  const tabs = () => [...navigation.querySelectorAll('[data-page]')]
  const selectPage = (page, focus = false) => {
    const items = tabs()
    const tab = items.find((item) => item.dataset.page === page)
    if (!tab) return
    if (activePage !== page) {
      content.scrollTop = 0
      status.hidden = true
    }
    activePage = page
    for (const item of items) {
      const current = item === tab
      item.setAttribute('aria-selected', String(current))
      item.tabIndex = current ? 0 : -1
    }
    for (const panel of settings.querySelectorAll('[data-page-panel]')) {
      panel.hidden = panel.dataset.pagePanel !== page
    }
    if (focus) tab.focus()
  }

  navigation.addEventListener('click', ({ target }) => {
    const tab = target.closest('[data-page]')
    if (tab) selectPage(tab.dataset.page, true)
  })

  navigation.addEventListener('keydown', (event) => {
    const items = tabs()
    const index = items.indexOf(event.target)
    if (index === -1) return
    let next
    switch (event.key) {
      case 'ArrowUp':
        next = (index - 1 + items.length) % items.length
        break
      case 'ArrowDown':
        next = (index + 1) % items.length
        break
      case 'Home':
        next = 0
        break
      case 'End':
        next = items.length - 1
        break
      default:
        return
    }
    event.preventDefault()
    selectPage(items[next].dataset.page, true)
  })

  const favoriteRows = () => [...settings.querySelectorAll('.favorite')]
  const favoriteOrder = () => favoriteRows().map((row) => row.dataset.id)
  const orderChanged = () => {
    const visible = favoriteOrder()
    return savedFavoriteOrder.filter((id) => !removedFavorites.has(id)).some((id, index) => visible[index] !== id)
  }

  const ranks = () => {
    favoriteRows().forEach((row, index) => {
      row.querySelector('.rank').textContent = String(index + 1)
    })
  }

  const updateFavoriteControls = () => {
    const dirty = removedFavorites.size > 0 || orderChanged()
    const rows = favoriteRows()
    for (const button of settings.querySelectorAll('.favorite-actions button')) button.disabled = !dirty
    for (const row of rows) row.querySelector('.handle').hidden = rows.length < 2
    const empty = settings.querySelector('[data-favorites-empty]')
    if (empty) empty.hidden = rows.length > 0
  }

  const showError = (error, reveal = false) => {
    status.textContent = String(error)
    delete status.dataset.success
    status.hidden = false
    if (reveal === true) status.scrollIntoView({ block: 'nearest' })
  }

  const renderSettings = async (discard = false) => {
    if (drag) {
      refreshAfterDrag = true
      return
    }
    const request = ++version
    try {
      const fragment = await core.invoke('settings_view')
      if (request !== version) return
      if (drag) {
        refreshAfterDrag = true
        return
      }
      const order = !discard && orderChanged() ? favoriteOrder() : []
      if (discard) removedFavorites.clear()
      const focusedUpdate = document.activeElement.closest('#updates button[data-action]')?.dataset.action
      const editor = settings.querySelector('.tag-editor:not([hidden])')
      const draft = editor && {
        tag: editor.closest('.tag-row').dataset.tag,
        name: editor.elements.name.value,
        color: editor.elements.color.value,
        field: editor.contains(document.activeElement) ? document.activeElement.name : null,
      }
      const focusTab = navigation.contains(document.activeElement)
      const scrollPosition = content.scrollTop
      document.documentElement.lang = fragment.language
      navigation.setAttribute('aria-label', fragment.title)
      navigation.innerHTML = fragment.navigation
      settings.innerHTML = fragment.content
      selectPage(activePage, focusTab)
      content.scrollTop = scrollPosition
      const rows = new Map(favoriteRows().map((row) => [row.dataset.id, row]))
      savedFavoriteOrder = [...rows.keys()]
      for (const id of removedFavorites) {
        const row = rows.get(id)
        if (row) {
          row.remove()
          rows.delete(id)
        } else {
          removedFavorites.delete(id)
        }
      }
      const list = settings.querySelector('#favorites')
      if (list) {
        let position = 0
        for (const id of order) {
          const row = rows.get(id)
          if (!row) continue
          const target = list.children[position++]
          if (row !== target) list.insertBefore(row, target)
        }
      }
      if (order.length || removedFavorites.size) ranks()
      updateFavoriteControls()
      if (focusedUpdate)
        settings.querySelector(`#updates button[data-action="${focusedUpdate}"]`)?.focus({ preventScroll: true })
      if (draft) {
        const tag = [...settings.querySelectorAll('.tag-row')].find((row) => row.dataset.tag === draft.tag)
        if (tag) {
          const form = editTag(tag)
          form.elements.name.value = draft.name
          form.elements.color.value = draft.color
          updateColor(form)
          if (draft.field && activePage === 'tags') form.elements[draft.field]?.focus({ preventScroll: true })
        }
      }
    } catch (error) {
      showError(error)
    }
  }

  const refresh = (discard) => (pageRefresh = renderSettings(discard))

  const refreshUpdates = async () => {
    const request = ++updateRequest
    await pageRefresh
    const updates = settings.querySelector('#updates')
    if (!updates || pending || request !== updateRequest) return
    const pageVersion = version
    try {
      const fragment = await core.invoke('settings_view')
      if (pending || request !== updateRequest) return
      if (pageVersion !== version) return refreshUpdates()
      const template = document.createElement('template')
      template.innerHTML = fragment.content
      const next = template.content.querySelector('#updates')
      if (!next) return
      updates.querySelector('[data-update-version]').textContent =
        next.querySelector('[data-update-version]').textContent
      const currentStatus = updates.querySelector('[role="status"]')
      const nextStatus = next.querySelector('[role="status"]')
      if (currentStatus.innerHTML !== nextStatus.innerHTML) currentStatus.innerHTML = nextStatus.innerHTML
      for (const action of ['restartToUpdate', 'checkUpdates']) {
        const selector = `[data-action="${action}"]`
        const current = updates.querySelector(selector)
        const button = next.querySelector(selector)
        if (current && button) current.setAttribute('aria-disabled', button.getAttribute('aria-disabled') ?? 'false')
        else if (button) updates.querySelector('.update-actions .controls').prepend(button)
        else current?.remove()
      }
    } catch (error) {
      showError(error)
    }
  }

  const fetchJson = async (url) => {
    try {
      const response = await fetch(url, { cache: 'no-store', signal: AbortSignal.timeout(5000) })
      if (response.ok) return await response.json()
    } catch {
      // The host keeps its cached data when the request fails.
    }
    return null
  }

  const run = async (action, done, fetchReleaseMetadata = false) => {
    if (pending) return
    pending = true
    status.hidden = true
    ++version
    try {
      if (action.type === 'exportLibrary') {
        const exported = await core.invoke('export_library_backup')
        if (exported) {
          status.textContent = exported
          status.dataset.success = ''
          status.hidden = false
          status.scrollIntoView({ block: 'nearest' })
        }
        return
      }
      if (action.type === 'reloadTools') {
        action.catalog = await fetchJson(
          'https://raw.githubusercontent.com/thejoaov/tray-link/main/crates/tray-core/assets/supported-tool-catalog.json',
        )
      }
      if (fetchReleaseMetadata) {
        action.release = await fetchJson('https://api.github.com/repos/thejoaov/tray-link/releases/latest')
      }
      await core.invoke('settings_action', { action })
      done?.()
    } catch (error) {
      showError(error, true)
    } finally {
      pending = false
      await refresh()
    }
  }

  const updateColor = (form) => {
    form.querySelectorAll('.swatch').forEach((button) => {
      button.setAttribute('aria-pressed', String(form.elements.color.value === button.dataset.color))
    })
  }

  const closeTag = (row) => {
    row.querySelector('.tag-summary').hidden = false
    const form = row.querySelector('form')
    form.hidden = true
    form.reset()
  }

  const editTag = (row) => {
    const previous = settings.querySelector('.tag-editor:not([hidden])')
    if (previous && previous.closest('.tag-row') !== row) closeTag(previous.closest('.tag-row'))
    row.querySelector('.tag-summary').hidden = true
    const form = row.querySelector('form')
    form.hidden = false
    updateColor(form)
    return form
  }

  settings.addEventListener('change', ({ target }) => {
    const { select: type, toggle: key, kind } = target.dataset
    const value = target.value
    if ('startup' in target.dataset) run({ type: 'startup', enabled: target.checked })
    else if (key) run({ type: 'toggle', key, value: target.checked })
    else if (type === 'locale') run({ type, locale: value })
    else if (type === 'grouping') run({ type, mode: value })
    else if (type === 'defaultTool') run({ type, kind, command: value })
    else if (type === 'editTool' && value) {
      target.value = ''
      run({ type: 'addTool', kind, command: value })
    }
  })

  settings.addEventListener('click', ({ target }) => {
    const button = target.closest('button[data-action]')
    if (!button || button.getAttribute('aria-disabled') === 'true') return
    const { action: type, kind, color, target: link } = button.dataset
    const row = button.closest('.tag-row')
    switch (type) {
      case 'editTag':
        editTag(row).elements.name.focus()
        break
      case 'cancelTag':
        closeTag(row)
        row.querySelector('[data-action=editTag]').focus()
        break
      case 'chooseColor':
        button.form.elements.color.value = color
        updateColor(button.form)
        break
      case 'removeTag':
        run({ type, tag: row.dataset.tag })
        break
      case 'addTool':
        run({ type, kind })
        break
      case 'openLink':
        run({ type, target: link })
        break
      case 'checkUpdates':
        run({ type }, undefined, button.hasAttribute('data-release-metadata'))
        break
      case 'restartToUpdate':
      case 'installCli':
      case 'uninstallCli':
      case 'reloadTools':
      case 'migrate':
      case 'openConfig':
      case 'exportLibrary':
      case 'restoreLibrary':
        run({ type })
        break
      case 'removeFavorite': {
        if (pending || drag) break
        const favorite = button.closest('.favorite')
        const neighbor = favorite.nextElementSibling ?? favorite.previousElementSibling
        removedFavorites.add(favorite.dataset.id)
        favorite.remove()
        ranks()
        updateFavoriteControls()
        ;(neighbor?.querySelector('.remove-favorite') ?? settings.querySelector('.save-favorites'))?.focus()
        break
      }
      case 'saveFavorites':
        run({ type, order: favoriteOrder(), removed: [...removedFavorites] }, () => {
          savedFavoriteOrder = favoriteOrder()
          removedFavorites.clear()
        })
        break
      case 'discardFavorites':
        if (pending || drag) break
        pending = true
        refresh(true).finally(() => {
          pending = false
          settings.querySelector('.remove-favorite')?.focus()
        })
        break
    }
  })

  settings.addEventListener('submit', (event) => {
    event.preventDefault()
    const form = event.target
    run(
      {
        type: 'saveTag',
        old: form.closest('.tag-row').dataset.tag,
        name: form.elements.name.value,
        color: form.elements.color.value,
      },
      () => closeTag(form.closest('.tag-row')),
    )
  })

  settings.addEventListener('keydown', (event) => {
    const handle = event.target.closest('.handle')
    if (!handle || pending || drag || !['ArrowUp', 'ArrowDown'].includes(event.key)) return
    event.preventDefault()
    const row = handle.closest('.favorite')
    if (event.key === 'ArrowUp' && row.previousElementSibling) row.previousElementSibling.before(row)
    if (event.key === 'ArrowDown' && row.nextElementSibling) row.nextElementSibling.after(row)
    handle.focus()
    ranks()
    updateFavoriteControls()
  })

  settings.addEventListener('pointerdown', (event) => {
    const handle = event.target.closest('.handle')
    if (!handle || event.button !== 0 || pending || drag) return
    const row = handle.closest('.favorite')
    drag = { row, handle, pointer: event.pointerId, next: row.nextElementSibling }
    handle.setPointerCapture(event.pointerId)
    row.classList.add('dragging')
    event.preventDefault()
  })

  settings.addEventListener('pointermove', ({ pointerId, clientY }) => {
    if (drag?.pointer !== pointerId) return
    const list = drag.row.parentElement
    const { top, bottom } = content.getBoundingClientRect()
    if (clientY < top + 28) content.scrollBy(0, -12)
    if (clientY > bottom - 28) content.scrollBy(0, 12)
    const before = favoriteRows().find((row) => {
      const { top, height } = row.getBoundingClientRect()
      return clientY < top + height / 2 && row !== drag.row
    })
    if ((before ?? null) === drag.row.nextElementSibling) return
    list.insertBefore(drag.row, before ?? null)
    drag.handle.setPointerCapture(pointerId)
    ranks()
  })

  const finishDrag = (event) => {
    if (drag?.pointer !== event.pointerId) return
    const { row, handle, pointer, next } = drag
    drag = null
    if (handle.hasPointerCapture(pointer)) handle.releasePointerCapture(pointer)
    row.classList.remove('dragging')
    if (event.type === 'pointercancel') row.parentElement.insertBefore(row, next)
    ranks()
    updateFavoriteControls()
    if (refreshAfterDrag) {
      refreshAfterDrag = false
      refresh()
    }
  }

  settings.addEventListener('pointerup', finishDrag)
  settings.addEventListener('pointercancel', finishDrag)
  const refreshWhenIdle = () => {
    if (!pending) refresh()
  }
  window.addEventListener('focus', refreshWhenIdle)
  event.listen('preferencesChanged', refreshWhenIdle).catch(showError)
  event.listen('appUpdateChanged', refreshUpdates).catch(showError)
  refresh()
})()
