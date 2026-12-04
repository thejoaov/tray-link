export type ProjectSortMode = 'manual' | 'alphaAsc' | 'alphaDesc' | 'dateAsc' | 'dateDesc'

type ListedProject = {
  id: string
  name: string
  path: string
  position: number
  createdAt: string
  lastOpenedAt?: string
  isFavorite?: boolean
  favoritePosition?: number
  tag?: string
}

export type ProjectListInput = {
  projects: ListedProject[]
  sortMode: ProjectSortMode
  groupingMode: 'none' | 'tag' | 'parentFolder' | 'alphabetical'
  search: string
  collapsed: Record<string, boolean>
  locale: string
}

type HeaderKey = 'favorites' | 'projectsTitle' | 'uncategorized'

type ProjectListRow =
  | { type: 'header'; id: string; label: string; labelKey?: HeaderKey }
  | { type: 'project'; id: string; projectIndex: number; isFavoriteSection: boolean; displayIndex: number }

export type ProjectListView = {
  rows: ProjectListRow[]
  tags: string[]
  recent: number[]
}

const parentFolder = (path: string) => {
  const segments = path
    .split('/')
    .map((segment) => segment.trim())
    .filter(Boolean)
  return segments.at(-2) ?? '/'
}

const alphabeticalGroup = (name: string) => {
  const letter = name.trim().charAt(0).toUpperCase()
  return letter >= 'A' && letter <= 'Z' ? letter : '#'
}

const position = (value?: number) => (typeof value === 'number' && Number.isFinite(value) ? value : 0)

const timestamp = (value = '') => {
  // Tray Link stores ISO dates. Keep other strings out of the chronological order.
  if (!/^\d{4}-\d{2}-\d{2}(?:[Tt]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:[Zz]|[+-]\d{2}:\d{2}))?$/.test(value)) {
    return Number.NEGATIVE_INFINITY
  }
  const parsed = Date.parse(value)
  return Number.isFinite(parsed) ? parsed : Number.NEGATIVE_INFINITY
}

export function projectListView(input: ProjectListInput): ProjectListView {
  const { projects, sortMode, groupingMode, search, collapsed } = input
  let locale = 'en-US'
  try {
    locale = Intl.getCanonicalLocales(input.locale)[0] ?? locale
  } catch {
    // Use the default locale for preferences written by older or external clients.
  }
  const compare = new Intl.Collator(locale, { numeric: true, sensitivity: 'base' }).compare
  const original = projects.map((_, index) => index)
  const sorted = [...original].sort((a, b) => {
    const left = projects[a]
    const right = projects[b]
    if (sortMode === 'alphaAsc') return compare(left.name, right.name) || compare(left.path, right.path)
    if (sortMode === 'alphaDesc') return compare(right.name, left.name) || compare(right.path, left.path)
    if (sortMode === 'dateAsc') return timestamp(left.createdAt) - timestamp(right.createdAt)
    if (sortMode === 'dateDesc') return timestamp(right.createdAt) - timestamp(left.createdAt)
    return position(left.position) - position(right.position)
  })
  const tags = [
    ...new Set(sorted.map((index) => projects[index].tag?.trim()).filter((tag): tag is string => !!tag)),
  ].sort(compare)
  const query = search.trim().toLocaleLowerCase(locale)
  const recent = query
    ? []
    : original
        .filter((index) => Boolean(projects[index].lastOpenedAt))
        .sort((a, b) => timestamp(projects[b].lastOpenedAt) - timestamp(projects[a].lastOpenedAt))
        .slice(0, 5)

  const rows: ProjectListRow[] = []
  const appendProjects = (indices: number[], first = 0, isFavoriteSection = false) => {
    indices.forEach((projectIndex, offset) => {
      const id = projects[projectIndex].id
      rows.push({
        type: 'project',
        id: isFavoriteSection ? `fav-${id}` : id,
        projectIndex,
        isFavoriteSection,
        displayIndex: first + offset,
      })
    })
  }

  if (query) {
    appendProjects(
      sorted.filter((index) => {
        const { name, path } = projects[index]
        return `${name} ${path}`.toLocaleLowerCase(locale).includes(query)
      }),
    )
    return { rows, tags, recent }
  }
  if (sortMode === 'manual' && groupingMode === 'none') {
    appendProjects(sorted)
    return { rows, tags, recent }
  }

  const favorites = sorted.filter((index) => projects[index].isFavorite)
  if (favorites.length) {
    if (sortMode === 'manual') {
      favorites.sort((a, b) => position(projects[a].favoritePosition) - position(projects[b].favoritePosition))
    }
    rows.push({ type: 'header', id: 'header-favorites', label: '', labelKey: 'favorites' })
    if (!collapsed['header-favorites']) appendProjects(favorites, 0, true)
  }

  if (groupingMode === 'none') {
    if (favorites.length) rows.push({ type: 'header', id: 'header-all-projects', label: '', labelKey: 'projectsTitle' })
    if (!favorites.length || !collapsed['header-all-projects']) appendProjects(original)
    return { rows, tags, recent }
  }

  const groups: Record<string, number[]> = Object.create(null)
  for (const index of sorted) {
    const project = projects[index]
    if (project.isFavorite) continue
    const group =
      groupingMode === 'tag'
        ? (project.tag?.trim() ?? '')
        : groupingMode === 'parentFolder'
          ? parentFolder(project.path)
          : alphabeticalGroup(project.name)
    groups[group] ??= []
    groups[group].push(index)
  }
  const prefix = groupingMode === 'tag' ? 'tag' : groupingMode === 'parentFolder' ? 'folder' : 'letter'
  const last = groupingMode === 'tag' ? '' : groupingMode === 'alphabetical' ? '#' : null
  const labels = Object.keys(groups)
    .filter((group) => group !== last)
    .sort(compare)
  if (last !== null && groups[last]) labels.push(last)
  let first = 0
  for (const label of labels) {
    const id = `header-${prefix}-${label || 'uncategorized'}`
    rows.push(label ? { type: 'header', id, label } : { type: 'header', id, label, labelKey: 'uncategorized' })
    if (collapsed[id]) continue
    const members = groups[label]
    appendProjects(members, first)
    first += members.length
  }
  return { rows, tags, recent }
}
