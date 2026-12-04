import desktopDialogs from './desktop-dialogs.json'
import desktopPopover from './desktop-popover.json'
import desktopSettings from './desktop-settings.json'
import { en } from './en'

export const pt: typeof en = {
  ...desktopDialogs.pt,
  ...desktopPopover.pt,
  ...desktopSettings.pt,
  displayButtonLabel: 'Exibição',
  sortButtonLabel: 'Ordenação',
  cycleProjectSortMode: 'Alternar ordenação dos projetos',
  sortProjectsTag: 'Ordenar projetos por tag',
  sortProjectsParentFolder: 'Ordenar projetos por pasta pai',
  sortProjectsDefaultDisplay: 'Ordenar projetos por exibição padrão',
  saved: 'Salvo',
  customEditorSaved: 'Editor personalizado salvo com sucesso.',
  customTerminalSaved: 'Terminal personalizado salvo com sucesso.',
  customAiToolSaved: 'Ferramenta de IA personalizada salva com sucesso.',
  cliInstallError: 'Falha ao instalar CLI: {{error}}',
  cliUninstallError: 'Falha ao desinstalar CLI: {{error}}',
  cliManagedByHomebrew: 'Esta instalação da CLI é gerenciada pelo Homebrew. Use o Homebrew para atualizar ou remover.',
  updaterChecking: 'Verificando atualizações…',
  updaterUpToDate: 'O Tray Link já está atualizado.',
  updaterAvailable: 'A versão {{version}} está disponível para instalar.',
  updaterInstalling: 'Instalando atualização… O Tray Link será reiniciado quando estiver pronto.',
  updaterInstalled: 'Atualização instalada. O Tray Link será reiniciado agora.',
  updaterError: 'Falha na atualização: {{error}}',
}
