;(() => {
  const { core } = window.__TAURI__
  const form = document.querySelector('#remote-project')
  const status = form.querySelector('.dialog-status')
  const { name, transport, target, path } = form.elements
  const cancel = form.querySelector('#cancel')
  const save = form.querySelector('[type=submit]')

  const showError = (error) => {
    status.textContent = String(error)
    status.hidden = false
  }

  transport.addEventListener('change', () => {
    for (const label of form.querySelectorAll('[data-ssh]')) {
      label.textContent = label.dataset[transport.value]
    }
    target.placeholder = transport.value === 'ssh' ? 'dev-server' : 'Ubuntu'
    target.value = ''
  })

  cancel.addEventListener('click', () => core.invoke('cancel_remote_project').catch(showError))
  form.addEventListener('submit', async (event) => {
    event.preventDefault()
    status.hidden = true
    save.disabled = true
    cancel.disabled = true
    try {
      await core.invoke('save_remote_project', {
        draft: { name: name.value, transport: transport.value, target: target.value, path: path.value },
      })
    } catch (error) {
      showError(error)
      save.disabled = false
      cancel.disabled = false
    }
  })
})()
