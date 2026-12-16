const { invoke } = window.__TAURI__.core
const form = document.getElementById('custom-tool')
const save = document.getElementById('save-tool')
const choose = document.getElementById('choose-icon')
const errorMessage = document.getElementById('tool-form-error')
const cancel = document.getElementById('cancel-tool')

function showError(error) {
  errorMessage.textContent = String(error)
  errorMessage.hidden = false
  errorMessage.scrollIntoView({ block: 'nearest' })
}

cancel.addEventListener('click', () => invoke('cancel_custom_tool').catch(showError))

choose.addEventListener('click', async () => {
  errorMessage.hidden = true
  choose.disabled = true
  try {
    const path = await invoke('choose_tool_icon')
    if (path) form.elements.namedItem('iconSource').value = path
  } catch (error) {
    showError(error)
  } finally {
    choose.disabled = false
  }
})

form.addEventListener('submit', async (event) => {
  event.preventDefault()
  if (save.disabled) return
  errorMessage.hidden = true
  save.disabled = true
  cancel.disabled = true
  try {
    await invoke('save_custom_tool', { draft: Object.fromEntries(new FormData(form)) })
  } catch (error) {
    showError(error)
  } finally {
    save.disabled = false
    cancel.disabled = false
  }
})
