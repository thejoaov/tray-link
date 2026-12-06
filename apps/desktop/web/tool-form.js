const { invoke } = window.__TAURI__.core
const form = document.getElementById('custom-tool')
const save = document.getElementById('save-tool')
const choose = document.getElementById('choose-icon')
const errorMessage = document.getElementById('tool-form-error')

function showError(error) {
  errorMessage.textContent = String(error)
  errorMessage.hidden = false
  errorMessage.scrollIntoView({ block: 'nearest' })
}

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
  try {
    await invoke('save_custom_tool', { draft: Object.fromEntries(new FormData(form)) })
  } catch (error) {
    showError(error)
  } finally {
    save.disabled = false
  }
})
