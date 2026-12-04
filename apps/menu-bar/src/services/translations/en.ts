import desktopDialogs from './desktop-dialogs.json'
import desktopPopover from './desktop-popover.json'
import desktopSettings from './desktop-settings.json'

export const en = {
  ...desktopDialogs.en,
  ...desktopPopover.en,
  ...desktopSettings.en,
  displayButtonLabel: 'Display',
  sortButtonLabel: 'Sorting',
  cycleProjectSortMode: 'Cycle project sorting',
  sortProjectsTag: 'Sort projects by tag',
  sortProjectsParentFolder: 'Sort projects by parent folder',
  sortProjectsDefaultDisplay: 'Sort projects by default display',
  saved: 'Saved',
  customEditorSaved: 'Custom editor saved successfully.',
  customTerminalSaved: 'Custom terminal saved successfully.',
  customAiToolSaved: 'Custom AI tool saved successfully.',
  cliInstallError: 'Failed to install CLI: {{error}}',
  cliUninstallError: 'Failed to uninstall CLI: {{error}}',
  cliManagedByHomebrew: 'This CLI installation is managed by Homebrew. Use Homebrew to update or remove it.',
  updaterChecking: 'Checking for updates…',
  updaterUpToDate: 'Tray Link is up to date.',
  updaterAvailable: 'Version {{version}} is available to install.',
  updaterInstalling: 'Installing update… Tray Link will restart when ready.',
  updaterInstalled: 'Update installed. Tray Link will restart now.',
  updaterError: 'Update failed: {{error}}',
}
