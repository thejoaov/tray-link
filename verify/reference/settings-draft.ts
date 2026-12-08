// Reference for the favorite draft of the Settings screen.
//
// The functions below are the rules that lived in apps/desktop/web/settings.js
// (`orderChanged`, the keyboard reorder and the save payload). They are copied
// here without their DOM calls so rust-anything can record what they return and
// compare the Rust port against it. The native Settings window calls the port.

export function visibleOrder(draftOrder: string[], removed: string[]): string[] {
  const dropped = new Set(removed)
  return draftOrder.filter((id) => !dropped.has(id))
}

// settings.js `orderChanged`: the visible draft differs from the saved order,
// ignoring the saved rows the user removed.
export function draftDirty(savedOrder: string[], draftOrder: string[], removed: string[]): boolean {
  const dropped = new Set(removed)
  const visible = visibleOrder(draftOrder, removed)
  return savedOrder.filter((id) => !dropped.has(id)).some((id, index) => visible[index] !== id)
}

// settings.js keyboard reorder: the row swaps with its previous or next sibling.
export function moveFavorite(draftOrder: string[], removed: string[], index: number, up: boolean): string[] {
  const visible = visibleOrder(draftOrder, removed)
  if (index < 0 || index >= visible.length) return [...draftOrder]
  const target = up ? index - 1 : index + 1
  if (target < 0 || target >= visible.length) return [...draftOrder]
  const id = visible[index]
  const neighbor = visible[target]
  const order = [...draftOrder]
  const from = order.indexOf(id)
  const to = order.indexOf(neighbor)
  if (from < 0 || to < 0) return order
  order[from] = neighbor
  order[to] = id
  return order
}

// settings.js saveFavorites payload: the visible order as the draft shows it,
// plus the ids the user removed, both in the order the screen holds them.
export function savePayload(draftOrder: string[], removed: string[]): { order: string[]; removed: string[] } {
  const dropped = new Set(removed)
  return {
    order: draftOrder.filter((id) => !dropped.has(id)),
    removed: [...removed],
  }
}
