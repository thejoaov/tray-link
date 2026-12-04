import {
  app,
  BrowserWindow,
  Display,
  ipcMain,
  Menu,
  MenuItemConstructorOptions,
  nativeTheme,
  Rectangle,
  screen,
  Tray,
} from 'electron'
import path from 'path'

import WindowManager from '../modules/WindowManager/main'
import { calculateTrayPosition } from './trayPosition'

export default class TrayGenerator {
  mainWindow: BrowserWindow
  tray: Tray | null

  constructor(mainWindow: BrowserWindow) {
    this.tray = null
    this.mainWindow = mainWindow
  }
  calculateWindowPosition = (display: Display) => {
    if (this.tray === null) {
      return
    }
    return calculateTrayPosition(
      display.workArea,
      this.tray.getBounds(),
      this.mainWindow.getBounds(),
      process.platform === 'linux',
    )
  }
  showWindow = (bounds?: Rectangle) => {
    const currentDisplay = bounds
      ? screen.getDisplayMatching(bounds)
      : screen.getDisplayNearestPoint(screen.getCursorScreenPoint())

    const { height, width } = currentDisplay.size
    this.mainWindow.webContents.send('popoverFocused', { screenSize: { height, width } })
    const position = this.calculateWindowPosition(currentDisplay)

    if (!position) {
      return
    }
    this.mainWindow.setPosition(position.x, position.y, false)
    if (process.platform === 'darwin') {
      this.mainWindow.setAlwaysOnTop(true, 'pop-up-menu')
      this.mainWindow.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true })
    }
    this.mainWindow.show()
    this.mainWindow.moveTop()
  }
  hideWindow = () => {
    this.mainWindow.hide()
  }
  toggleWindow = (_: KeyboardEvent, bounds: Rectangle) => {
    if (this.mainWindow.isVisible()) {
      this.hideWindow()
    } else {
      this.showWindow(bounds)
    }
  }
  rightClickMenu = () => {
    const menu: MenuItemConstructorOptions[] = [
      {
        label: 'Settings...',
        click() {
          WindowManager.openWindow('Settings', {
            // Keep in sync with menu-bar/src/windows/index.ts
            title: 'Settings',
            windowStyle: {
              height: 640,
              width: 600,
            },
          })
        },
      },
      {
        role: 'quit',
        accelerator: 'Command+Q',
      },
    ]
    this.tray?.popUpContextMenu(Menu.buildFromTemplate(menu))
  }
  createTray = () => {
    this.tray = new Tray(getIconPath())
    nativeTheme.addListener('updated', () => {
      this.tray?.setImage(getIconPath())
    })

    this.tray.setIgnoreDoubleClickEvents(true)
    this.tray.on('click', this.toggleWindow)
    this.tray.on('right-click', this.rightClickMenu)

    ipcMain.handle('open-popover', () => this.showWindow())
    ipcMain.handle('close-popover', this.hideWindow)

    app.on('open-url', () => this.showWindow())
    app.on('second-instance', () => this.showWindow())

    this.mainWindow.on('blur', () => {
      if (!this.tray) {
        return
      }

      const cursor = screen.getCursorScreenPoint()
      const trayBounds = this.tray.getBounds()
      if (
        cursor.x >= trayBounds.x &&
        cursor.x <= trayBounds.x + trayBounds.width &&
        cursor.y >= trayBounds.y &&
        cursor.y <= trayBounds.y + trayBounds.height
      ) {
        // Cursor is within tray bounds, do not hide
        return
      }

      this.hideWindow()
    })
  }
}
module.exports = TrayGenerator

const getIconPath = () => {
  const iconName = getIconName()

  return path.join(path.dirname(__dirname), `${app.isPackaged ? '../..' : '..'}/assets/images/tray/${iconName}`)
}

const getIconName = () => {
  if (process.platform === 'darwin') {
    return 'iconTemplate.png'
  }

  if (process.platform === 'win32') {
    return 'icon.ico'
  }

  return 'icon.png'
}
