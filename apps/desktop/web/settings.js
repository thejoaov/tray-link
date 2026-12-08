;(() => {
  const { core, event } = window.__TAURI__
  const settings = document.querySelector('#settings')
  const status = document.querySelector('#status')
  let version = 0
  let pending = false
  let drag
  let refreshAfterDrag = false
  let dirtyFavorites = false
  const removedFavorites = new Set()

  const favoriteRows = () => [...settings.querySelectorAll('.favorite')]
  const ranks = () => {
    favoriteRows().forEach((row, index) => {
      row.querySelector('.rank').textContent = String(index + 1)
    })
  }

  const updateFavoriteControls = () => {
    const save = settings.querySelector('.save-favorites')
    const empty = settings.querySelector('[data-favorites-empty]')
    if (save) save.disabled = !dirtyFavorites && removedFavorites.size === 0
    if (empty) empty.hidden = favoriteRows().length > 0
  }

  const showError = (error) => {
    status.textContent = String(error)
    delete status.dataset.success
    status.hidden = false
  }

  const refresh = async () => {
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
      const order = dirtyFavorites ? favoriteRows().map((row) => row.dataset.id) : []
      const editor = settings.querySelector('.tag-editor:not([hidden])')
      const draft = editor && {
        tag: editor.closest('.tag-row').dataset.tag,
        name: editor.elements.name.value,
        color: editor.elements.color.value,
        field: editor.contains(document.activeElement) ? document.activeElement.name : null,
      }
      document.documentElement.lang = fragment.language
      settings.innerHTML = fragment.content
      const rows = new Map(favoriteRows().map((row) => [row.dataset.id, row]))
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
      dirtyFavorites = false
      if (list) {
        let position = 0
        for (const id of order) {
          const row = rows.get(id)
          if (!row) continue
          const target = list.children[position++]
          if (row !== target) {
            list.insertBefore(row, target)
            dirtyFavorites = true
          }
        }
      }
      if (order.length || removedFavorites.size) ranks()
      updateFavoriteControls()
      if (draft) {
        const tag = [...settings.querySelectorAll('.tag-row')].find((row) => row.dataset.tag === draft.tag)
        if (tag) {
          const form = editTag(tag)
          form.elements.name.value = draft.name
          form.elements.color.value = draft.color
          updateColor(form)
          if (draft.field) form.elements[draft.field]?.focus()
        }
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
      showError(error)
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
    if (!button) return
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
        run({ type, order: favoriteRows().map((item) => item.dataset.id), removed: [...removedFavorites] }, () => {
          dirtyFavorites = false
          removedFavorites.clear()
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

  settings.addEventListener('pointerdown', (event) => {
    const handle = event.target.closest('.handle')
    if (!handle || event.button !== 0 || pending) return
    const row = handle.closest('.favorite')
    drag = { row, handle, pointer: event.pointerId, next: row.nextElementSibling }
    handle.setPointerCapture(event.pointerId)
    row.classList.add('dragging')
    event.preventDefault()
  })

  settings.addEventListener('pointermove', ({ pointerId, clientY }) => {
    if (drag?.pointer !== pointerId) return
    const list = drag.row.parentElement
    const { top, bottom } = list.getBoundingClientRect()
    if (clientY < Math.max(top, 28)) window.scrollBy(0, -12)
    if (clientY > Math.min(bottom, window.innerHeight - 28)) window.scrollBy(0, 12)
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
    else if (row.nextElementSibling !== next) dirtyFavorites = true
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
  event.listen('appUpdateChanged', refreshWhenIdle).catch(showError)
  refresh()
})()
