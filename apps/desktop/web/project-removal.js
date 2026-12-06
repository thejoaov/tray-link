const { invoke } = window.__TAURI__.core
const form = document.getElementById('project-removal')
const confirm = document.getElementById('confirm-removal')
const cancel = document.getElementById('cancel-removal')
const deleteFromDisk = document.getElementById('delete-from-disk')
const errorMessage = document.getElementById('project-removal-error')

async function act(command, args) {
  if (confirm.disabled) return
  confirm.disabled = true
  cancel.disabled = true
  errorMessage.hidden = true
  try {
    await invoke(command, args)
  } catch (error) {
    errorMessage.textContent = String(error)
    errorMessage.hidden = false
  } finally {
    confirm.disabled = false
    cancel.disabled = false
  }
}

form.addEventListener('submit', (event) => {
  event.preventDefault()
  void act('confirm_project_removal', { deleteFromDisk: deleteFromDisk?.checked ?? false })
})
cancel.addEventListener('click', () => void act('cancel_project_removal'))
