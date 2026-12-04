// Temporary compatibility layer for comparing the current renderer in the Rust host.
;(() => {
  const { core, event } = window.__TAURI__
  const call =
    (module, method) =>
    (...args) =>
      core.invoke('invoke_desktop', { module, method, args }).catch((error) => {
        throw new Error(String(error))
      })
  const subscribe = (name, callback) => {
    const remove = event.listen(name, ({ payload }) => callback(payload))
    return { remove: () => void remove.then((unsubscribe) => unsubscribe()) }
  }
  const methods = (moduleName, names) => Object.fromEntries(names.map((name) => [name, call(moduleName, name)]))
  const listeners = new Map()
  const deviceEvents = {
    addListener(name, callback) {
      const callbacks = listeners.get(name) ?? new Set()
      callbacks.add(callback)
      listeners.set(name, callbacks)
      const subscription = subscribe(name, callback)
      return {
        remove() {
          callbacks.delete(callback)
          subscription.remove()
        },
      }
    },
    emit(name, ...args) {
      for (const callback of listeners.get(name) ?? []) callback(...args)
    },
  }
  window.__reactNativeElectronModules = {
    modules: {
      MenuBar: {
        projectListView: (input) => core.invoke('project_list_view', { input }),
        ...methods('MenuBar', [
          'openPopover',
          'closePopover',
          'requestProjectRemoval',
          'exitApp',
          'runCli',
          'showMultiOptionAlert',
          'setLoginItemEnabled',
          'setEnvVars',
        ]),
        initialScreenSize: { height: window.screen.height, width: window.screen.width },
        addListener: subscribe,
      },
      DeviceEventEmitter: deviceEvents,
      Linking: {
        ...methods('Linking', ['openURL', 'getInitialURL']),
        canOpenURL: async () => true,
        addEventListener: (_, listener) => subscribe('open-url', (url) => listener({ url })),
      },
      Alert: methods('Alert', ['alert']),
      AutoResizerRootViewManager: methods('AutoResizerRootViewManager', ['setPopoverSize']),
      WindowManager: methods('WindowManager', ['openWindow', 'closeWindow']),
      FilePicker: methods('FilePicker', ['pickFolder', 'pickFolders', 'pickFileWithFilenameExtension']),
      Storage: methods('Storage', [
        'getItem',
        'setItem',
        'removeItem',
        'getAllKeys',
        'clear',
        'appendErrorLog',
        'getErrorLogPath',
        'getConfigPath',
      ]),
      ShellUtils: methods('ShellUtils', [
        'openInEditor',
        'openInTerminal',
        'openInTerminalWithCommand',
        'openInFinder',
        'openPathWithSystem',
        'which',
        'fileExists',
        'getFileIconDataUrl',
        'loadLegacyTrayLinkData',
        'removeFromDisk',
        'isCliInstalled',
        'installCli',
        'uninstallCli',
        'installAppUpdate',
      ]),
    },
  }
})()
