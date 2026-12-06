;(() => {
  const { core } = window.__TAURI__
  const dialog = document.querySelector('#backup-restore')
  const choose = dialog.querySelector('#choose-backup')
  const close = dialog.querySelector('#close-restore')
  const form = dialog.querySelector('form')
  const list = dialog.querySelector('#backup-projects')
  const filename = dialog.querySelector('#backup-file')
  const counts = dialog.querySelector('#backup-counts')
  const status = dialog.querySelector('.dialog-status')
  const preferences = dialog.querySelector('#restore-preferences')
  const customTools = dialog.querySelector('#restore-custom-tools')
  const restore = form.querySelector('[type=submit]')
  const cancel = dialog.querySelector('#cancel-restore')
  const template = dialog.querySelector('template')
  let draft
  let pending = false

  const message = (text, success = false) => {
    status.textContent = String(text)
    status.toggleAttribute('data-success', success)
    status.hidden = false
  }

  const updateButtons = () => {
    choose.disabled = pending
    cancel.disabled = pending
    close.hidden = Boolean(draft)
    close.disabled = pending
    customTools.disabled = pending || !preferences.checked
    const unavailable = draft?.projects.filter((project) => !project.available && !project.skip).length ?? 0
    restore.disabled = pending || !draft || unavailable > 0
    if (draft) {
      counts.textContent = dialog.dataset.previewCount
        .replace('{total}', draft.projects.length)
        .replace('{missing}', unavailable)
    }
  }

  const run = async (callback) => {
    if (pending) return
    pending = true
    status.hidden = true
    updateButtons()
    try {
      await callback()
    } catch (error) {
      message(error)
    } finally {
      pending = false
      updateButtons()
    }
  }

  const previewRow = (project) => {
    const row = template.content.firstElementChild.cloneNode(true)
    const name = row.querySelector('.preview-name')
    const path = row.querySelector('.preview-path')
    const missing = row.querySelector('.missing-folder')
    const duplicate = row.querySelector('.duplicate-project')
    const remap = row.querySelector('.remap')
    const skip = row.querySelector('.skip')
    const render = () => {
      path.textContent = project.replacement || project.path
      path.title = project.replacement ? project.path : ''
      missing.hidden = project.available || project.skip
      duplicate.hidden = !project.duplicate || project.skip || !project.available
      skip.closest('label').hidden = project.duplicate && !project.skip
      row.classList.toggle('skipped', Boolean(project.skip))
      remap.disabled = Boolean(project.skip)
    }
    name.textContent = project.name
    remap.hidden = project.remote
    remap.setAttribute('aria-label', `${remap.textContent} · ${project.name}`)
    skip.addEventListener('change', () => {
      project.skip = skip.checked
      render()
      updateButtons()
    })
    remap.addEventListener('click', () =>
      run(async () => {
        const folder = await core.invoke('choose_library_folder')
        if (folder === null) return
        project.replacement = folder.path
        project.duplicate = folder.duplicate
        project.available = true
        render()
      }),
    )
    render()
    return row
  }

  choose.addEventListener('click', () =>
    run(async () => {
      const preview = await core.invoke('preview_library_backup')
      if (!preview) return
      draft = preview
      preferences.checked = true
      customTools.checked = false
      filename.textContent = preview.filename
      filename.title = preview.filename
      filename.hidden = !preview.filename
      const rows = document.createDocumentFragment()
      for (const project of draft.projects) rows.append(previewRow(project))
      list.replaceChildren(rows)
      list.hidden = !draft.projects.length
      form.hidden = false
    }),
  )

  form.addEventListener('submit', (event) => {
    event.preventDefault()
    if (restore.disabled) return
    void run(async () => {
      const mappings = draft.projects
        .filter(({ replacement, skip }) => replacement || skip)
        .map(({ id, replacement, skip }) => ({ id, path: replacement ?? null, skip: Boolean(skip) }))
      const result = await core.invoke('restore_library_backup', {
        token: draft.token,
        mappings,
        preferences: preferences.checked,
        customTools: preferences.checked && customTools.checked,
      })
      message(
        dialog.dataset.summary
          .replace('{added}', result.added)
          .replace('{duplicates}', result.duplicates)
          .replace('{skipped}', result.skipped),
        true,
      )
      draft = undefined
      form.hidden = true
      filename.hidden = true
      list.replaceChildren()
    })
  })

  const closeDialog = () => core.invoke('close_library_backup').catch((error) => message(error))
  cancel.addEventListener('click', closeDialog)
  close.addEventListener('click', closeDialog)
  preferences.addEventListener('change', updateButtons)
})()
