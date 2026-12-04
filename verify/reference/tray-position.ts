type Rectangle = { x: number; y: number; width: number; height: number }
type Size = { width: number; height: number }

export function calculateTrayPosition(workArea: Rectangle, trayBounds: Rectangle, window: Size, isLinux: boolean) {
  const dimensions = [
    workArea.x,
    workArea.y,
    workArea.width,
    workArea.height,
    trayBounds.x,
    trayBounds.y,
    trayBounds.width,
    trayBounds.height,
    window.width,
    window.height,
  ]
  if (!dimensions.every(Number.isFinite)) {
    throw new Error('Expected finite tray dimensions')
  }

  const padding = 12
  const trayCenterX = trayBounds.x + trayBounds.width / 2
  const trayCenterY = trayBounds.y + trayBounds.height / 2
  const distanceToLeft = trayCenterX - workArea.x
  const distanceToRight = workArea.x + workArea.width - trayCenterX
  const distanceToTop = trayCenterY - workArea.y
  const distanceToBottom = workArea.y + workArea.height - trayCenterY
  const missingTray =
    isLinux && trayBounds.x === 0 && trayBounds.y === 0 && trayBounds.width === 0 && trayBounds.height === 0
  const isLeft = !missingTray && distanceToLeft < distanceToRight
  const isTop = missingTray || distanceToTop < distanceToBottom

  return {
    x: isLeft ? workArea.x + padding : workArea.x + workArea.width - window.width - padding,
    y: isTop ? workArea.y + padding : workArea.y + workArea.height - window.height - padding,
  }
}
