const projects = [
  { id: 'p10', name: 'Projeto 10', path: '/work/2/projeto 10', tag: 'Team 10', createdAt: '2026-09-02T00:00:00Z', position: 5, lastOpenedAt: '2026-10-02T00:00:00Z' },
  { id: 'p2b', name: 'Projeto 2', path: '/work/2/z', isFavorite: true, favoritePosition: 1, tag: 'Team 2', createdAt: '2026-09-01T19:00:00-03:00', position: 0, lastOpenedAt: '2026-10-01T20:00:00-03:00' },
  { id: 'p2a', name: 'projeto 2', path: '/work/02/á', tag: ' Team 2 ', createdAt: '2026-09-01T22:00:00Z', position: 1, lastOpenedAt: '2026-10-02T00:00:00Z' },
  { id: 'ac', name: 'Árvore', path: '/work/natureza/árvore', tag: '02', createdAt: '2026-08-31', position: 2, lastOpenedAt: '2026-08-31T00:00:00Z' },
  { id: 'dev', name: 'Atlas', path: '/atlas', tag: '2', createdAt: '2026-06-10T14:45:00.100Z', position: 3, lastOpenedAt: '2026-10-03T00:00:00Z' },
  { id: 'bye', name: '😀 Renové', path: '/work/équipe/bye', isFavorite: true, favoritePosition: 0, createdAt: '2026-06-10T14:45:00.900Z', position: 4, lastOpenedAt: '2026-09-01T00:00:00Z' },
  { id: 'win', name: 'Window', path: 'C:\\Users\\QA\\window', tag: 'Equipe', createdAt: '2026-07-10T14:45:00Z', position: 6, lastOpenedAt: '2026-09-02T00:00:00Z' },
  { id: 'outside', name: '\uFEFF99 Notes', path: '/work/notes', tag: '  ', createdAt: '2026-09-02T02:00:00+02:00', position: 7 },
]

export function projectListCases() {
  const fixture = { projects, sortMode: 'manual', groupingMode: 'none', search: '', collapsed: {}, locale: 'en-US' }
  const cases = []
  for (const sortMode of ['manual', 'alphaAsc', 'alphaDesc', 'dateAsc', 'dateDesc']) {
    for (const groupingMode of ['none', 'tag', 'parentFolder', 'alphabetical']) {
      cases.push({ ...fixture, sortMode, groupingMode })
    }
  }
  for (const test of [
    { search: 'projeTO 2', collapsed: { 'header-favorites': true } },
    { search: '  /NATUREZA/  ', groupingMode: 'tag', sortMode: 'alphaDesc', locale: 'pt-BR' },
    { search: 'ninGÚn resultAdo', groupingMode: 'parentFolder', locale: 'es' },
    { search: '\uFEFFARVORE\uFEFF' },
    { search: '\uFEFFÁRVORE\uFEFF', groupingMode: 'alphabetical' },
    { search: 'c:\\users\\qa\\window' },
    { collapsed: { 'header-favorites': true, 'header-tag-Team 2': true, 'header-tag-uncategorized': true }, groupingMode: 'tag' },
    { collapsed: { 'header-folder-2': true, 'header-folder-/': true }, groupingMode: 'parentFolder', sortMode: 'dateDesc' },
    { collapsed: { 'header-all-projects': true }, sortMode: 'alphaAsc' },
    { projects: projects.filter((project) => !project.isFavorite), collapsed: { 'header-all-projects': true }, sortMode: 'alphaAsc' },
    { projects: [], groupingMode: 'alphabetical', locale: 'pt-BR' },
    { projects: [], search: 'anything' },
    { projects: [{ id: 'letter', name: 'Ipek', path: '/opt/test', position: 0 }], search: 'ıPEK', locale: 'tr' },
    { projects: [{ id: 'plain', name: 'Espacio', path: '/work/espacio' }] },
    { locale: 'invalid locale', sortMode: 'alphaAsc', groupingMode: 'tag' },
    { projects: [{ ...projects[0], createdAt: 'unknown', lastOpenedAt: 'unknown' }, projects[2]], sortMode: 'dateDesc', search: '/work' },
  ]) {
    cases.push({ ...fixture, ...test })
  }
  return cases
}
