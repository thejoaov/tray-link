import desktopDialogs from './desktop-dialogs.json'
import desktopPopover from './desktop-popover.json'
import desktopSettings from './desktop-settings.json'
import { en } from './en'

export const es: typeof en = {
  ...desktopDialogs.es,
  ...desktopPopover.es,
  ...desktopSettings.es,
  displayButtonLabel: 'Exhibición',
  sortButtonLabel: 'Ordenación',
  cycleProjectSortMode: 'Alternar orden de proyectos',
  sortProjectsTag: 'Ordenar proyectos por etiqueta',
  sortProjectsParentFolder: 'Ordenar proyectos por carpeta superior',
  sortProjectsDefaultDisplay: 'Ordenar proyectos por exhibición predeterminada',
  saved: 'Guardado',
  customEditorSaved: 'Editor personalizado guardado con éxito.',
  customTerminalSaved: 'Terminal personalizado guardado con éxito.',
  customAiToolSaved: 'Herramienta de IA personalizada guardada con éxito.',
  cliInstallError: 'Error al instalar CLI: {{error}}',
  cliUninstallError: 'Error al desinstalar CLI: {{error}}',
  cliManagedByHomebrew:
    'Esta instalación de la CLI es administrada por Homebrew. Usa Homebrew para actualizarla o eliminarla.',
  updaterChecking: 'Buscando actualizaciones…',
  updaterUpToDate: 'Tray Link ya está actualizado.',
  updaterAvailable: 'La versión {{version}} está disponible para instalar.',
  updaterInstalling: 'Instalando actualización… Tray Link se reiniciará cuando esté listo.',
  updaterInstalled: 'Actualización instalada. Tray Link se reiniciará ahora.',
  updaterError: 'Error de actualización: {{error}}',
}
