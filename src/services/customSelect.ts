type PressTarget = 'trigger' | 'option' | 'popup'

interface MenuGroupEntry {
  kind: 'group'
  label: string
}

interface MenuOptionEntry {
  kind: 'option'
  option: HTMLOptionElement
  index: number
  label: string
  disabled: boolean
}

type MenuEntry = MenuGroupEntry | MenuOptionEntry

interface RestoredAttributes {
  haspopup: string | null
  expanded: string | null
  controls: string | null
  activeDescendant: string | null
}

interface SelectState {
  select: HTMLSelectElement
  popup: HTMLDivElement | null
  entries: MenuEntry[]
  optionElements: Map<number, HTMLDivElement>
  open: boolean
  highlightedIndex: number
  highlightedOption: HTMLOptionElement | null
  pointerDown: boolean
  pointerId: number | null
  pressTarget: PressTarget | null
  pressStartedOpen: boolean
  pressStartedOnOption: number | null
  pressStartX: number
  pressStartY: number
  lastPointerX: number
  lastPointerY: number
  dragEnteredOption: boolean
  edgeDirection: -1 | 0 | 1
  edgeRaf: number
  edgeAutoScrolled: boolean
  suppressClick: boolean
  clickGuardTimer: number
  typeaheadBuffer: string
  typeaheadAt: number
  typeaheadTimer: number
  restored: RestoredAttributes
}

const POPUP_CLASS = 'sm-select-popup'
const OPTION_CLASS = 'sm-select-option'
const MAX_LIST_HEIGHT = 360
const MIN_LIST_HEIGHT = 46
const VIEWPORT_MARGIN = 8
const POPUP_GAP = 6
const EDGE_ZONE = 30
const OUTER_EDGE_ZONE = 44

let popupSequence = 0

function isSelectEligible(select: HTMLSelectElement): boolean {
  if (select.multiple || select.hasAttribute('multiple')) return false
  if (select.size > 1) return false
  return true
}

function isSelectDisabled(select: HTMLSelectElement): boolean {
  return select.disabled || select.matches(':disabled')
}

function isOptionDisabled(option: HTMLOptionElement): boolean {
  if (option.disabled || option.matches(':disabled')) return true
  const parent = option.parentElement
  return parent instanceof HTMLOptGroupElement && parent.disabled
}

function isIndexDisabled(select: HTMLSelectElement, index: number): boolean {
  const option = select.options[index]
  return !option || isOptionDisabled(option)
}

function normalizeLabel(value: string): string {
  return value.replace(/\s+/g, ' ').trim()
}

function optionLabel(option: HTMLOptionElement): string {
  const label = normalizeLabel(option.label || option.textContent || option.value || '')
  return label || normalizeLabel(option.value) || ' '
}

function accessibleName(select: HTMLSelectElement): string {
  const aria = normalizeLabel(select.getAttribute('aria-label') || '')
  if (aria) return aria
  const title = normalizeLabel(select.getAttribute('title') || '')
  if (title) return title
  const label = select.labels?.[0]
  if (label) {
    const pieces: string[] = []
    label.childNodes.forEach((node) => {
      if (node === select || (node instanceof Element && node.contains(select))) return
      if (node instanceof HTMLSelectElement) return
      const text = normalizeLabel(node.textContent || '')
      if (text) pieces.push(text)
    })
    const text = pieces.join(' ').trim()
    if (text) return text
  }
  return '选项'
}

function buildEntries(select: HTMLSelectElement): MenuEntry[] {
  const entries: MenuEntry[] = []
  for (const child of Array.from(select.children)) {
    if (child instanceof HTMLOptionElement) {
      entries.push({
        kind: 'option',
        option: child,
        index: child.index,
        label: optionLabel(child),
        disabled: isOptionDisabled(child),
      })
    } else if (child instanceof HTMLOptGroupElement) {
      const options = Array.from(child.children).filter(
        (node): node is HTMLOptionElement => node instanceof HTMLOptionElement,
      )
      if (!options.length) continue
      const groupLabel = normalizeLabel(child.label)
      if (groupLabel) entries.push({ kind: 'group', label: groupLabel })
      for (const option of options) {
        entries.push({
          kind: 'option',
          option,
          index: option.index,
          label: optionLabel(option),
          disabled: isOptionDisabled(option),
        })
      }
    }
  }
  return entries
}

function findEnabledIndex(
  select: HTMLSelectElement,
  start: number,
  direction: 1 | -1,
  wrap = true,
): number {
  const count = select.options.length
  if (count === 0) return -1
  let index = ((start % count) + count) % count
  for (let step = 0; step < count; step += 1) {
    if (!isIndexDisabled(select, index)) return index
    const next = index + direction
    if (!wrap && (next < 0 || next >= count)) return -1
    index = ((next % count) + count) % count
  }
  return -1
}

function firstEnabledIndex(select: HTMLSelectElement): number {
  return findEnabledIndex(select, 0, 1, false)
}

function lastEnabledIndex(select: HTMLSelectElement): number {
  return findEnabledIndex(select, select.options.length - 1, -1, false)
}

function stepEnabledIndex(
  select: HTMLSelectElement,
  from: number,
  direction: 1 | -1,
  steps: number,
  wrap: boolean,
): number {
  const count = select.options.length
  if (count === 0) return -1
  let index = from
  let moved = 0
  while (moved < steps) {
    const next = findEnabledIndex(select, index + direction, direction, wrap)
    if (next < 0 || next === index) break
    if (!wrap && ((direction > 0 && next < index) || (direction < 0 && next > index))) break
    index = next
    moved += 1
  }
  return index
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value))
}

export function installCustomSelects(): () => void {
  const instances = new Map<HTMLSelectElement, SelectState>()
  let activeState: SelectState | null = null
  let reconcileRaf = 0
  let repositionRaf = 0
  let disposed = false

  function createState(select: HTMLSelectElement): SelectState {
    return {
      select,
      popup: null,
      entries: [],
      optionElements: new Map(),
      open: false,
      highlightedIndex: -1,
      highlightedOption: null,
      pointerDown: false,
      pointerId: null,
      pressTarget: null,
      pressStartedOpen: false,
      pressStartedOnOption: null,
      pressStartX: 0,
      pressStartY: 0,
      lastPointerX: 0,
      lastPointerY: 0,
      dragEnteredOption: false,
      edgeDirection: 0,
      edgeRaf: 0,
      edgeAutoScrolled: false,
      suppressClick: false,
      clickGuardTimer: 0,
      typeaheadBuffer: '',
      typeaheadAt: 0,
      typeaheadTimer: 0,
      restored: {
        haspopup: select.getAttribute('aria-haspopup'),
        expanded: select.getAttribute('aria-expanded'),
        controls: select.getAttribute('aria-controls'),
        activeDescendant: select.getAttribute('aria-activedescendant'),
      },
    }
  }

  function restoreAttribute(element: Element, name: string, value: string | null): void {
    if (value === null) element.removeAttribute(name)
    else element.setAttribute(name, value)
  }

  function enhanceSelect(select: HTMLSelectElement): void {
    if (instances.has(select)) return
    if (!isSelectEligible(select)) return
    const state = createState(select)
    instances.set(select, state)
    select.classList.add('sm-select-enhanced')
    select.dataset.smSelectEnhanced = 'true'
    select.setAttribute('aria-haspopup', 'listbox')
    select.setAttribute('aria-expanded', 'false')
  }

  function enhanceTree(root: ParentNode): void {
    if (root instanceof HTMLSelectElement) {
      enhanceSelect(root)
      return
    }
    root.querySelectorAll<HTMLSelectElement>('select').forEach(enhanceSelect)
  }

  function destroyState(state: SelectState): void {
    if (state === activeState) closeSelect(state)
    if (state.clickGuardTimer) window.clearTimeout(state.clickGuardTimer)
    if (state.typeaheadTimer) window.clearTimeout(state.typeaheadTimer)
    instances.delete(state.select)
    state.select.classList.remove('sm-select-enhanced')
    delete state.select.dataset.smSelectEnhanced
    delete state.select.dataset.smSelectOpen
    restoreAttribute(state.select, 'aria-haspopup', state.restored.haspopup)
    restoreAttribute(state.select, 'aria-expanded', state.restored.expanded)
    restoreAttribute(state.select, 'aria-controls', state.restored.controls)
    restoreAttribute(state.select, 'aria-activedescendant', state.restored.activeDescendant)
  }

  function stopEdgeScroll(state: SelectState): void {
    if (state.edgeRaf) {
      window.cancelAnimationFrame(state.edgeRaf)
      state.edgeRaf = 0
    }
    state.edgeDirection = 0
  }

  function closeSelect(state: SelectState): void {
    stopEdgeScroll(state)
    state.open = false
    state.pointerDown = false
    state.pointerId = null
    state.pressTarget = null
    state.pressStartedOpen = false
    state.pressStartedOnOption = null
    state.dragEnteredOption = false
    state.edgeAutoScrolled = false
    state.entries = []
    state.optionElements.clear()
    state.highlightedIndex = -1
    state.highlightedOption = null
    state.typeaheadBuffer = ''
    if (state.typeaheadTimer) {
      window.clearTimeout(state.typeaheadTimer)
      state.typeaheadTimer = 0
    }
    if (state.popup && state.popup.contains(document.activeElement)) {
      state.select.focus({ preventScroll: true })
    }
    state.popup?.remove()
    state.popup = null
    if (activeState === state) activeState = null
    state.select.setAttribute('aria-expanded', 'false')
    state.select.removeAttribute('aria-controls')
    state.select.removeAttribute('aria-activedescendant')
    delete state.select.dataset.smSelectOpen
  }

  function updateSelectionClasses(state: SelectState): void {
    const selectedIndex = state.select.selectedIndex
    state.optionElements.forEach((element, index) => {
      const selected = index === selectedIndex
      element.classList.toggle('is-selected', selected)
      element.setAttribute('aria-selected', selected ? 'true' : 'false')
    })
  }

  function syncHighlightVisual(state: SelectState): void {
    const select = state.select
    state.optionElements.forEach((element, index) => {
      element.classList.toggle('is-active', index === state.highlightedIndex)
    })
    if (state.highlightedIndex >= 0 && !isIndexDisabled(select, state.highlightedIndex)) {
      const id = state.optionElements.get(state.highlightedIndex)?.id
      if (id) select.setAttribute('aria-activedescendant', id)
      return
    }
    select.removeAttribute('aria-activedescendant')
  }

  function scrollHighlightIntoView(state: SelectState): void {
    if (!state.popup || state.highlightedIndex < 0) return
    const option = state.optionElements.get(state.highlightedIndex)
    if (!option) return
    const popupRect = state.popup.getBoundingClientRect()
    const optionRect = option.getBoundingClientRect()
    const topInset = 4
    const bottomInset = 4
    if (optionRect.top < popupRect.top + topInset) {
      state.popup.scrollTop -= popupRect.top + topInset - optionRect.top
    } else if (optionRect.bottom > popupRect.bottom - bottomInset) {
      state.popup.scrollTop += optionRect.bottom - (popupRect.bottom - bottomInset)
    }
  }

  function setHighlighted(
    state: SelectState,
    index: number,
    options: { scroll?: boolean } = {},
  ): boolean {
    if (index < 0 || index >= state.select.options.length) return false
    if (isIndexDisabled(state.select, index)) return false
    state.highlightedIndex = index
    state.highlightedOption = state.select.options[index] ?? null
    syncHighlightVisual(state)
    if (options.scroll && state.popup) scrollHighlightIntoView(state)
    return true
  }

  function createPopup(state: SelectState): HTMLDivElement {
    const popup = document.createElement('div')
    popup.className = `${POPUP_CLASS} is-measuring`
    popup.id = `sm-select-listbox-${++popupSequence}`
    popup.setAttribute('role', 'listbox')
    popup.setAttribute('tabindex', '-1')
    popup.setAttribute('aria-label', accessibleName(state.select))
    popup.addEventListener('pointerover', (event) => {
      if (!state.open || state.pointerDown) return
      const optionElement = closestOption(event.target)
      if (!optionElement) return
      const index = optionIndex(optionElement)
      if (index !== null) setHighlighted(state, index, { scroll: false })
    })
    state.popup = popup
    return popup
  }

  function renderEntries(state: SelectState, preserveScroll: boolean): void {
    const popup = state.popup
    if (!popup) return
    const previousScroll = preserveScroll ? popup.scrollTop : 0
    state.entries = buildEntries(state.select)
    state.optionElements.clear()
    const fragment = document.createDocumentFragment()
    const selectedIndex = state.select.selectedIndex

    for (const entry of state.entries) {
      if (entry.kind === 'group') {
        const group = document.createElement('div')
        group.className = 'sm-select-group'
        group.setAttribute('role', 'presentation')
        group.textContent = entry.label
        fragment.appendChild(group)
        continue
      }

      const optionElement = document.createElement('div')
      optionElement.id = `${popup.id}-option-${entry.index}`
      optionElement.className = OPTION_CLASS
      optionElement.dataset.smOptionIndex = String(entry.index)
      optionElement.setAttribute('role', 'option')
      optionElement.setAttribute('aria-selected', entry.index === selectedIndex ? 'true' : 'false')
      optionElement.setAttribute('aria-disabled', entry.disabled ? 'true' : 'false')
      optionElement.title = entry.label
      if (entry.disabled) optionElement.classList.add('is-disabled')
      if (entry.index === selectedIndex) optionElement.classList.add('is-selected')

      const label = document.createElement('span')
      label.className = 'sm-select-option-label'
      label.textContent = entry.label
      const check = document.createElement('span')
      check.className = 'sm-select-check'
      check.setAttribute('aria-hidden', 'true')
      optionElement.append(label, check)
      fragment.appendChild(optionElement)
      state.optionElements.set(entry.index, optionElement)
    }

    popup.replaceChildren(fragment)
    if (preserveScroll) popup.scrollTop = previousScroll
  }

  function positionPopup(state: SelectState): void {
    const popup = state.popup
    if (!popup || !state.open) return
    const select = state.select
    const rect = select.getBoundingClientRect()
    const viewportWidth = window.innerWidth
    const viewportHeight = window.innerHeight
    if (
      rect.width <= 0
      || rect.height <= 0
      || rect.bottom < -4
      || rect.top > viewportHeight + 4
      || rect.right < 0
      || rect.left > viewportWidth
    ) {
      closeSelect(state)
      return
    }

    const previousScroll = popup.scrollTop
    const width = Math.min(
      Math.max(rect.width, 200),
      420,
      Math.max(120, viewportWidth - VIEWPORT_MARGIN * 2),
    )
    popup.style.left = '0px'
    popup.style.top = '0px'
    popup.style.width = `${width}px`
    popup.style.maxHeight = `${MAX_LIST_HEIGHT}px`

    // Measuring at 0,0 also resolves a transformed dialog containing block.
    const origin = popup.getBoundingClientRect()
    const naturalHeight = Math.min(popup.offsetHeight, MAX_LIST_HEIGHT)
    const spaceBelow = Math.max(0, viewportHeight - rect.bottom - POPUP_GAP - VIEWPORT_MARGIN)
    const spaceAbove = Math.max(0, rect.top - POPUP_GAP - VIEWPORT_MARGIN)
    const placeAbove = spaceBelow < naturalHeight && spaceAbove > spaceBelow
    const available = placeAbove ? spaceAbove : spaceBelow
    const maxHeight = Math.max(MIN_LIST_HEIGHT, Math.min(MAX_LIST_HEIGHT, available))
    popup.style.maxHeight = `${maxHeight}px`
    const actualHeight = popup.offsetHeight
    let top = placeAbove ? rect.top - POPUP_GAP - actualHeight : rect.bottom + POPUP_GAP
    if (top < VIEWPORT_MARGIN) top = VIEWPORT_MARGIN
    if (top + actualHeight > viewportHeight - VIEWPORT_MARGIN) {
      top = Math.max(VIEWPORT_MARGIN, viewportHeight - VIEWPORT_MARGIN - actualHeight)
    }
    const left = clamp(
      rect.left,
      VIEWPORT_MARGIN,
      Math.max(VIEWPORT_MARGIN, viewportWidth - VIEWPORT_MARGIN - width),
    )
    popup.style.left = `${left - origin.left}px`
    popup.style.top = `${top - origin.top}px`
    popup.scrollTop = previousScroll
  }

  function openSelect(state: SelectState, initialIndex?: number): boolean {
    const select = state.select
    if (!select.isConnected || isSelectDisabled(select) || select.options.length === 0) return false
    if (activeState && activeState !== state) closeSelect(activeState)
    if (state.open && state.popup) {
      const requested = initialIndex ?? state.highlightedIndex
      if (requested >= 0) setHighlighted(state, requested, { scroll: true })
      return true
    }
    if (!activeState) activeState = state
    const popup = createPopup(state)
    popup.setAttribute('aria-label', accessibleName(select))
    const host = select.closest('dialog[open]') ?? document.body
    host.appendChild(popup)
    state.open = true
    select.setAttribute('aria-expanded', 'true')
    select.setAttribute('aria-controls', popup.id)
    select.dataset.smSelectOpen = 'true'
    renderEntries(state, false)

    const selected = select.selectedIndex
    let highlight = initialIndex ?? selected
    if (highlight < 0 || highlight >= select.options.length || isIndexDisabled(select, highlight)) {
      highlight = findEnabledIndex(select, selected >= 0 ? selected : 0, 1, true)
    }
    if (highlight < 0) highlight = firstEnabledIndex(select)
    state.highlightedIndex = highlight
    state.highlightedOption = highlight >= 0 ? select.options[highlight] ?? null : null
    positionPopup(state)
    if (state.open) {
      syncHighlightVisual(state)
      scrollHighlightIntoView(state)
      popup.classList.remove('is-measuring')
    }
    return state.open
  }

  function refreshOpenPopup(state: SelectState): void {
    if (!state.open || !state.popup || !state.select.isConnected) return
    if (isSelectDisabled(state.select) || state.select.options.length === 0) {
      closeSelect(state)
      return
    }
    const previousOption = state.highlightedOption
    const previousIndex = state.highlightedIndex
    state.popup.setAttribute('aria-label', accessibleName(state.select))
    renderEntries(state, true)
    let nextHighlight = -1
    if (previousOption && previousOption.isConnected) {
      nextHighlight = Array.from(state.select.options).indexOf(previousOption)
    }
    if (nextHighlight < 0 || isIndexDisabled(state.select, nextHighlight)) {
      if (previousIndex >= 0 && previousIndex < state.select.options.length && !isIndexDisabled(state.select, previousIndex)) {
        nextHighlight = previousIndex
      } else {
        const selected = state.select.selectedIndex
        nextHighlight = findEnabledIndex(state.select, selected >= 0 ? selected : 0, 1, true)
      }
    }
    if (nextHighlight < 0) nextHighlight = firstEnabledIndex(state.select)
    state.highlightedIndex = nextHighlight
    state.highlightedOption = nextHighlight >= 0 ? state.select.options[nextHighlight] ?? null : null
    updateSelectionClasses(state)
    syncHighlightVisual(state)
    positionPopup(state)
  }

  function commitIndex(state: SelectState, index: number): boolean {
    const select = state.select
    if (index < 0 || index >= select.options.length || isIndexDisabled(select, index)) return false
    const previousIndex = select.selectedIndex
    const changed = previousIndex !== index
    if (changed) select.selectedIndex = index
    closeSelect(state)
    if (changed) {
      select.dispatchEvent(new Event('change', { bubbles: true }))
    }
    return changed
  }

  function optionIndexFromElement(element: Element): number | null {
    const raw = element.getAttribute('data-sm-option-index')
    if (raw === null) return null
    const index = Number.parseInt(raw, 10)
    return Number.isFinite(index) ? index : null
  }

  function closestOption(target: EventTarget | null): HTMLDivElement | null {
    if (!(target instanceof Element)) return null
    const candidate = target.closest<HTMLElement>(`.${OPTION_CLASS}`)
    return candidate instanceof HTMLDivElement ? candidate : null
  }

  function optionIndex(element: Element | null): number | null {
    if (!element) return null
    return optionIndexFromElement(element)
  }

  function popupOptionAtPoint(state: SelectState, x: number, y: number): HTMLDivElement | null {
    if (!state.popup) return null
    const target = document.elementFromPoint(x, y)
    const optionElement = closestOption(target)
    if (!optionElement || !state.popup.contains(optionElement)) return null
    return optionElement
  }

  function isPointInsidePopup(state: SelectState, x: number, y: number): boolean {
    if (!state.popup) return false
    const rect = state.popup.getBoundingClientRect()
    return x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom
  }

  function edgeVisibleEnabledIndex(state: SelectState, direction: 1 | -1): number {
    const popup = state.popup
    if (!popup) return -1
    const popupRect = popup.getBoundingClientRect()
    let candidate = -1
    state.optionElements.forEach((element, index) => {
      if (isIndexDisabled(state.select, index)) return
      const rect = element.getBoundingClientRect()
      const visible = rect.bottom > popupRect.top + 2 && rect.top < popupRect.bottom - 2
      if (!visible) return
      if (candidate < 0 || (direction > 0 ? index > candidate : index < candidate)) {
        candidate = index
      }
    })
    return candidate
  }

  function syncEdgeHighlight(state: SelectState): void {
    if (!state.popup) return
    const hit = popupOptionAtPoint(state, state.lastPointerX, state.lastPointerY)
    if (hit) {
      const index = optionIndex(hit)
      if (index !== null && !isIndexDisabled(state.select, index)) {
        state.dragEnteredOption = true
        setHighlighted(state, index, { scroll: false })
      }
      return
    }
    const direction = state.edgeDirection || (state.lastPointerY >= state.popup.getBoundingClientRect().bottom - EDGE_ZONE ? 1 : -1)
    const edgeIndex = edgeVisibleEnabledIndex(state, direction)
    if (edgeIndex >= 0) setHighlighted(state, edgeIndex, { scroll: false })
  }

  function edgeSpeed(state: SelectState, rect: DOMRect): number {
    const outside = state.edgeDirection > 0
      ? state.lastPointerY - (rect.bottom - EDGE_ZONE)
      : (rect.top + EDGE_ZONE) - state.lastPointerY
    const ratio = clamp(outside / (EDGE_ZONE + OUTER_EDGE_ZONE), 0, 1)
    return 4 + ratio * 13
  }

  function stepEdgeScroll(state: SelectState): void {
    state.edgeRaf = 0
    if (
      disposed
      || activeState !== state
      || !state.open
      || !state.pointerDown
      || !state.popup
      || state.edgeDirection === 0
    ) {
      return
    }
    const popup = state.popup
    const maxScroll = popup.scrollHeight - popup.clientHeight
    if (maxScroll <= 1) {
      state.edgeDirection = 0
      return
    }
    const rect = popup.getBoundingClientRect()
    const previous = popup.scrollTop
    const next = clamp(previous + state.edgeDirection * edgeSpeed(state, rect), 0, maxScroll)
    if (Math.abs(next - previous) < 0.01) {
      state.edgeDirection = 0
      return
    }
    popup.scrollTop = next
    state.edgeAutoScrolled = true
    syncEdgeHighlight(state)
    state.edgeRaf = window.requestAnimationFrame(() => stepEdgeScroll(state))
  }

  function updateEdgeState(state: SelectState): void {
    if (!state.pointerDown || !state.popup) {
      stopEdgeScroll(state)
      return
    }
    const popup = state.popup
    const maxScroll = popup.scrollHeight - popup.clientHeight
    if (maxScroll <= 1) {
      stopEdgeScroll(state)
      return
    }
    const rect = popup.getBoundingClientRect()
    const x = state.lastPointerX
    const y = state.lastPointerY
    const horizontallyNear = x >= rect.left - 32 && x <= rect.right + 32
    const innerMargin = state.dragEnteredOption ? OUTER_EDGE_ZONE : 0
    const insideVertically = y >= rect.top && y <= rect.bottom
    let direction: -1 | 0 | 1 = 0
    if (horizontallyNear && (insideVertically || state.dragEnteredOption)) {
      if (y >= rect.bottom - EDGE_ZONE && y <= rect.bottom + innerMargin) direction = 1
      else if (y <= rect.top + EDGE_ZONE && y >= rect.top - innerMargin) direction = -1
    }
    if (direction > 0 && popup.scrollTop >= maxScroll - 0.5) direction = 0
    if (direction < 0 && popup.scrollTop <= 0.5) direction = 0
    state.edgeDirection = direction
    if (direction !== 0 && !state.edgeRaf) {
      state.edgeRaf = window.requestAnimationFrame(() => stepEdgeScroll(state))
    } else if (direction === 0 && state.edgeRaf) {
      window.cancelAnimationFrame(state.edgeRaf)
      state.edgeRaf = 0
    }
  }

  function stopPointerInteraction(state: SelectState): void {
    stopEdgeScroll(state)
    state.pointerDown = false
    state.pointerId = null
    state.pressTarget = null
    state.pressStartedOnOption = null
    state.dragEnteredOption = false
    state.edgeAutoScrolled = false
  }

  function guardFollowingClick(state: SelectState): void {
    state.suppressClick = true
    if (state.clickGuardTimer) window.clearTimeout(state.clickGuardTimer)
    state.clickGuardTimer = window.setTimeout(() => {
      state.suppressClick = false
      state.clickGuardTimer = 0
    }, 140)
  }

  function focusSelect(select: HTMLSelectElement): void {
    if (document.activeElement === select) return
    try {
      select.focus({ preventScroll: true })
    } catch {
      select.focus()
    }
  }

  function resolveEnhancedTrigger(target: EventTarget | null): SelectState | null {
    if (!(target instanceof Element)) return null
    if (target instanceof HTMLSelectElement) {
      return instances.get(target) ?? null
    }
    const label = target.closest('label')
    if (label instanceof HTMLLabelElement && label.control instanceof HTMLSelectElement) {
      return instances.get(label.control) ?? null
    }
    return null
  }

  function beginPointerTracking(
    state: SelectState,
    event: PointerEvent,
    target: PressTarget,
    startedOpen: boolean,
    startedOption: number | null,
  ): void {
    stopEdgeScroll(state)
    state.pointerDown = true
    state.pointerId = event.pointerId
    state.pressTarget = target
    state.pressStartedOpen = startedOpen
    state.pressStartedOnOption = startedOption
    state.pressStartX = event.clientX
    state.pressStartY = event.clientY
    state.lastPointerX = event.clientX
    state.lastPointerY = event.clientY
    state.dragEnteredOption = target === 'option'
    state.edgeAutoScrolled = false
    guardFollowingClick(state)
  }

  function handlePointerDown(event: PointerEvent): void {
    if (disposed) return
    const target = event.target
    if (!(target instanceof Element)) return

    if (activeState?.popup && activeState.popup.contains(target)) {
      const optionElement = closestOption(target)
      if (optionElement) {
        event.preventDefault()
        if (event.button !== 0) return
        const index = optionIndex(optionElement)
        if (index === null || isIndexDisabled(activeState.select, index)) return
        focusSelect(activeState.select)
        setHighlighted(activeState, index, { scroll: false })
        beginPointerTracking(activeState, event, 'option', true, index)
        return
      }
      if (event.button === 0) {
        focusSelect(activeState.select)
        beginPointerTracking(activeState, event, 'popup', true, null)
        window.requestAnimationFrame(() => {
          if (activeState?.open && activeState.pointerDown && activeState.pressTarget === 'popup') {
            focusSelect(activeState.select)
          }
        })
      }
      return
    }

    const triggerState = resolveEnhancedTrigger(target)
    if (triggerState) {
      const select = triggerState.select
      if (isSelectDisabled(select)) return
      event.preventDefault()
      if (event.button !== 0) return
      const wasOpen = triggerState === activeState && triggerState.open
      focusSelect(select)
      if (!wasOpen) openSelect(triggerState)
      if (triggerState.open) {
        beginPointerTracking(triggerState, event, 'trigger', wasOpen, null)
      }
      return
    }

    if (activeState) closeSelect(activeState)
  }

  function handleMouseDown(event: MouseEvent): void {
    const target = event.target
    if (!(target instanceof Element)) return
    if (activeState?.popup && activeState.popup.contains(target)) {
      if (closestOption(target)) event.preventDefault()
      return
    }
    const state = resolveEnhancedTrigger(target)
    if (state) event.preventDefault()
  }

  function handlePointerMove(event: PointerEvent): void {
    const state = activeState
    if (!state || !state.open || !state.popup) return
    if (!state.pointerDown || state.pointerId !== event.pointerId) return
    state.lastPointerX = event.clientX
    state.lastPointerY = event.clientY
    if (state.pressTarget === 'popup') return
    updateEdgeState(state)
    const hit = popupOptionAtPoint(state, event.clientX, event.clientY)
    if (hit) {
      const index = optionIndex(hit)
      if (index !== null && !isIndexDisabled(state.select, index)) {
        state.dragEnteredOption = true
        setHighlighted(state, index, { scroll: false })
        updateEdgeState(state)
      }
      return
    }
    if (state.edgeDirection !== 0 || state.edgeAutoScrolled) syncEdgeHighlight(state)
  }

  function finishPointerInteraction(state: SelectState, event: PointerEvent, cancelled: boolean): void {
    if (!state.pointerDown || state.pointerId !== event.pointerId) return
    const pressTarget = state.pressTarget
    const startedOpen = state.pressStartedOpen
    const startedOnOption = state.pressStartedOnOption
    const dragEntered = state.dragEnteredOption
    const edgeScrolled = state.edgeAutoScrolled
    const distance = Math.hypot(
      event.clientX - state.pressStartX,
      event.clientY - state.pressStartY,
    )
    const insidePopup = isPointInsidePopup(state, event.clientX, event.clientY)
    const releaseOption = popupOptionAtPoint(state, event.clientX, event.clientY)
    const releaseIndex = optionIndex(releaseOption)
    const releaseDisabled = releaseIndex !== null && isIndexDisabled(state.select, releaseIndex)
    const releaseEnabled = releaseIndex !== null && !releaseDisabled
    const highlighted = state.highlightedIndex
    stopPointerInteraction(state)

    if (cancelled) {
      closeSelect(state)
      return
    }
    guardFollowingClick(state)
    if (pressTarget === 'popup') {
      focusSelect(state.select)
      return
    }
    if (releaseDisabled) {
      focusSelect(state.select)
      return
    }

    if (pressTarget === 'trigger') {
      if (releaseEnabled && releaseIndex !== null) {
        commitIndex(state, releaseIndex)
        return
      }
      if (edgeScrolled && highlighted >= 0) {
        commitIndex(state, highlighted)
        return
      }
      if (dragEntered && (insidePopup || distance >= 6) && highlighted >= 0) {
        commitIndex(state, highlighted)
        return
      }
      if (distance < 5) {
        if (startedOpen) closeSelect(state)
        else focusSelect(state.select)
      }
      return
    }

    if (pressTarget === 'option' && startedOnOption !== null) {
      if (releaseEnabled && releaseIndex !== null) {
        commitIndex(state, releaseIndex)
        return
      }
      if (edgeScrolled && highlighted >= 0) {
        commitIndex(state, highlighted)
        return
      }
      if (insidePopup && dragEntered && distance >= 4 && highlighted >= 0) {
        commitIndex(state, highlighted)
        return
      }
      // Releasing an option drag outside the list behaves like a cancelled click.
      closeSelect(state)
    }
  }

  function handlePointerUp(event: PointerEvent): void {
    const state = activeState
    if (!state) return
    finishPointerInteraction(state, event, false)
  }

  function handlePointerCancel(event: PointerEvent): void {
    const state = activeState
    if (!state) return
    finishPointerInteraction(state, event, true)
  }

  function handleClick(event: MouseEvent): void {
    const target = event.target
    if (target instanceof Element && activeState?.popup?.contains(target)) {
      event.preventDefault()
      return
    }
    const state = resolveEnhancedTrigger(target)
    if (!state) return
    event.preventDefault()
    if (state.suppressClick) {
      state.suppressClick = false
      return
    }
    if (isSelectDisabled(state.select)) return
    focusSelect(state.select)
    if (activeState === state && state.open) closeSelect(state)
    else openSelect(state)
  }

  function handleFocusOut(event: FocusEvent): void {
    const state = activeState
    if (!state || !state.open || !(event.target instanceof HTMLSelectElement)) return
    if (event.target !== state.select) return
    if (state.pointerDown) return
    const next = event.relatedTarget
    if (next instanceof Node && state.popup?.contains(next)) return
    window.setTimeout(() => {
      if (activeState === state && state.open && document.activeElement !== state.select) {
        closeSelect(state)
      }
    }, 0)
  }

  function handleChange(event: Event): void {
    const target = event.target
    if (!(target instanceof HTMLSelectElement)) return
    const state = instances.get(target)
    if (!state || activeState !== state || !state.open) return
    updateSelectionClasses(state)
    if (!state.pointerDown) {
      const selected = state.select.selectedIndex
      if (selected >= 0 && !isIndexDisabled(state.select, selected)) {
        setHighlighted(state, selected, { scroll: true })
      }
    }
  }

  function moveHighlightFromKeyboard(state: SelectState, direction: 1 | -1, steps = 1): void {
    const select = state.select
    const from = state.highlightedIndex >= 0 ? state.highlightedIndex : select.selectedIndex
    const next = findEnabledIndex(select, from + direction, direction, true)
    if (next >= 0 && next !== from) setHighlighted(state, next, { scroll: true })
    if (steps > 1) {
      const farther = stepEnabledIndex(select, state.highlightedIndex, direction, steps - 1, true)
      if (farther >= 0) setHighlighted(state, farther, { scroll: true })
    }
  }

  function handleTypeahead(state: SelectState, key: string): boolean {
    const now = performance.now()
    const withinWindow = now - state.typeaheadAt < 650
    state.typeaheadBuffer = (withinWindow ? state.typeaheadBuffer : '') + key.toLocaleLowerCase()
    state.typeaheadAt = now
    if (state.typeaheadTimer) window.clearTimeout(state.typeaheadTimer)
    state.typeaheadTimer = window.setTimeout(() => {
      state.typeaheadBuffer = ''
    }, 650)
    const count = state.select.options.length
    if (!count || !state.typeaheadBuffer) return false
    const start = state.highlightedIndex >= 0 ? state.highlightedIndex : state.select.selectedIndex
    for (let offset = 1; offset <= count; offset += 1) {
      const index = ((start + offset) % count + count) % count
      if (isIndexDisabled(state.select, index)) continue
      const label = optionLabel(state.select.options[index]).toLocaleLowerCase()
      if (label.startsWith(state.typeaheadBuffer)) {
        setHighlighted(state, index, { scroll: true })
        return true
      }
    }
    return false
  }

  function handleKeyDown(event: KeyboardEvent): void {
    if (disposed || event.isComposing || event.ctrlKey || event.metaKey) return
    const target = event.target
    if (!(target instanceof HTMLSelectElement)) return
    const state = instances.get(target)
    if (!state || isSelectDisabled(state.select)) return
    const isOpen = activeState === state && state.open

    if (!isOpen) {
      switch (event.key) {
        case 'Enter':
        case ' ':
        case 'F4': {
          event.preventDefault()
          event.stopPropagation()
          openSelect(state)
          return
        }
        case 'ArrowDown':
        case 'ArrowUp': {
          event.preventDefault()
          event.stopPropagation()
          if (!openSelect(state)) return
          if (event.altKey) return
          const direction = event.key === 'ArrowDown' ? 1 : -1
          moveHighlightFromKeyboard(state, direction)
          return
        }
        case 'Home':
        case 'End': {
          event.preventDefault()
          event.stopPropagation()
          if (!openSelect(state)) return
          const index = event.key === 'Home' ? firstEnabledIndex(state.select) : lastEnabledIndex(state.select)
          if (index >= 0) setHighlighted(state, index, { scroll: true })
          return
        }
        case 'PageDown':
        case 'PageUp': {
          event.preventDefault()
          event.stopPropagation()
          if (!openSelect(state)) return
          const direction = event.key === 'PageDown' ? 1 : -1
          const current = state.highlightedIndex
          const next = stepEnabledIndex(state.select, current, direction, 6, false)
          if (next >= 0) setHighlighted(state, next, { scroll: true })
          return
        }
        default:
          return
      }
    }

    switch (event.key) {
      case 'ArrowDown':
        event.preventDefault()
        event.stopPropagation()
        moveHighlightFromKeyboard(state, 1)
        return
      case 'ArrowUp':
        event.preventDefault()
        event.stopPropagation()
        moveHighlightFromKeyboard(state, -1)
        return
      case 'Home': {
        event.preventDefault()
        event.stopPropagation()
        const index = firstEnabledIndex(state.select)
        if (index >= 0) setHighlighted(state, index, { scroll: true })
        return
      }
      case 'End': {
        event.preventDefault()
        event.stopPropagation()
        const index = lastEnabledIndex(state.select)
        if (index >= 0) setHighlighted(state, index, { scroll: true })
        return
      }
      case 'PageDown': {
        event.preventDefault()
        event.stopPropagation()
        const next = stepEnabledIndex(state.select, state.highlightedIndex, 1, 6, true)
        if (next >= 0) setHighlighted(state, next, { scroll: true })
        return
      }
      case 'PageUp': {
        event.preventDefault()
        event.stopPropagation()
        const next = stepEnabledIndex(state.select, state.highlightedIndex, -1, 6, true)
        if (next >= 0) setHighlighted(state, next, { scroll: true })
        return
      }
      case 'Enter':
      case ' ': {
        event.preventDefault()
        event.stopPropagation()
        if (state.highlightedIndex >= 0) commitIndex(state, state.highlightedIndex)
        else closeSelect(state)
        return
      }
      case 'Escape':
        event.preventDefault()
        event.stopPropagation()
        closeSelect(state)
        return
      case 'Tab':
        closeSelect(state)
        return
      case 'F4':
        event.preventDefault()
        event.stopPropagation()
        closeSelect(state)
        return
      default:
        if (event.key.length === 1 && !event.altKey && event.key !== ' ') {
          if (handleTypeahead(state, event.key)) {
            event.preventDefault()
            event.stopPropagation()
          }
        }
    }
  }

  function wheelDelta(event: WheelEvent): number {
    const raw = Math.abs(event.deltaY) >= Math.abs(event.deltaX) ? event.deltaY : event.deltaX
    if (event.deltaMode === 1) return raw * 16
    if (event.deltaMode === 2) return raw * window.innerHeight
    return raw
  }

  function handleWheel(event: WheelEvent): void {
    if (disposed || event.ctrlKey || event.metaKey) return
    const target = event.target
    if (!(target instanceof Element)) return

    if (activeState?.popup && activeState.popup.contains(target)) {
      const popup = activeState.popup
      if (popup.scrollHeight > popup.clientHeight + 1) {
        event.preventDefault()
        popup.scrollTop += wheelDelta(event)
      }
      return
    }

    const state = resolveEnhancedTrigger(target)
    if (!state || isSelectDisabled(state.select)) return
    if (activeState === state && state.open && state.popup) {
      if (state.popup.scrollHeight > state.popup.clientHeight + 1) {
        event.preventDefault()
        state.popup.scrollTop += wheelDelta(event)
      }
      return
    }
    if (state.select.options.length < 2 || event.altKey) return
    const delta = wheelDelta(event)
    if (delta === 0) return
    event.preventDefault()
    const direction: 1 | -1 = delta > 0 ? 1 : -1
    const from = state.select.selectedIndex
    const next = findEnabledIndex(state.select, from + direction, direction, true)
    if (next >= 0 && next !== from) commitIndex(state, next)
  }

  function handleDocumentScroll(event: Event): void {
    const state = activeState
    if (!state?.open || !state.popup) return
    if (event.target instanceof Node && state.popup.contains(event.target)) return
    if (repositionRaf) return
    repositionRaf = window.requestAnimationFrame(() => {
      repositionRaf = 0
      if (activeState?.open) positionPopup(activeState)
    })
  }

  function handleResize(): void {
    if (!activeState?.open) return
    positionPopup(activeState)
  }

  function handleWindowBlur(): void {
    if (activeState) closeSelect(activeState)
  }

  function handleVisibilityChange(): void {
    if (document.hidden && activeState) closeSelect(activeState)
  }

  function handleContextMenu(event: MouseEvent): void {
    if (activeState?.popup && event.target instanceof Node && activeState.popup.contains(event.target)) {
      event.preventDefault()
    }
  }

  function reconcile(): void {
    if (disposed) return
    document.querySelectorAll<HTMLSelectElement>('select').forEach(enhanceSelect)
    for (const state of Array.from(instances.values())) {
      if (!state.select.isConnected || !isSelectEligible(state.select)) {
        destroyState(state)
      } else if (activeState === state && isSelectDisabled(state.select)) {
        closeSelect(state)
      }
    }
    if (activeState && (!activeState.select.isConnected || !activeState.popup?.isConnected)) {
      closeSelect(activeState)
    }
  }

  function scheduleReconcile(): void {
    if (reconcileRaf || disposed) return
    reconcileRaf = window.requestAnimationFrame(() => {
      reconcileRaf = 0
      reconcile()
    })
  }

  function isInsideManagedPopup(node: Node): boolean {
    if (node instanceof Element) return node.closest(`.${POPUP_CLASS}`) !== null
    return node.parentElement?.closest(`.${POPUP_CLASS}`) !== null
  }

  const observer = new MutationObserver((records) => {
    if (disposed) return
    let activeNeedsRefresh = false
    let needsReconcile = false

    for (const record of records) {
      if (isInsideManagedPopup(record.target)) continue
      if (
        record.type === 'childList'
        && record.addedNodes.length + record.removedNodes.length > 0
        && Array.from(record.addedNodes).every(
          (node) => node instanceof Element && node.classList.contains(POPUP_CLASS),
        )
        && Array.from(record.removedNodes).every(
          (node) => node instanceof Element && node.classList.contains(POPUP_CLASS),
        )
      ) {
        continue
      }

      if (record.type === 'childList') {
        record.addedNodes.forEach((node) => {
          if (node instanceof Element) enhanceTree(node)
        })
        needsReconcile = true
        if (activeState?.open) {
          if (
            record.target === activeState.select
            || activeState.select.contains(record.target)
          ) {
            activeNeedsRefresh = true
          }
        }
      } else if (record.type === 'characterData') {
        if (activeState?.open && activeState.select.contains(record.target)) {
          activeNeedsRefresh = true
        }
      } else if (record.type === 'attributes') {
        const target = record.target
        if (target instanceof HTMLSelectElement) {
          const state = instances.get(target)
          if (state && !isSelectEligible(target)) {
            destroyState(state)
            needsReconcile = true
          } else if (state && activeState === state) {
            if (isSelectDisabled(target) || target.hidden) closeSelect(state)
            else if (record.attributeName === 'size') refreshOpenPopup(state)
          }
        } else if (
          (target instanceof HTMLOptionElement || target instanceof HTMLOptGroupElement)
          && activeState?.open
          && target.closest('select') === activeState.select
        ) {
          activeNeedsRefresh = true
        } else if (
          target instanceof HTMLDialogElement
          && record.attributeName === 'open'
          && !target.open
          && activeState?.open
          && target.contains(activeState.select)
        ) {
          closeSelect(activeState)
        }
        needsReconcile = true
      }
    }

    if (activeNeedsRefresh && activeState) refreshOpenPopup(activeState)
    if (activeState && (!activeState.select.isConnected || !activeState.popup?.isConnected)) {
      closeSelect(activeState)
    }
    if (needsReconcile) scheduleReconcile()
  })

  document.addEventListener('pointerdown', handlePointerDown, true)
  document.addEventListener('mousedown', handleMouseDown, true)
  window.addEventListener('pointermove', handlePointerMove, true)
  window.addEventListener('pointerup', handlePointerUp, true)
  window.addEventListener('pointercancel', handlePointerCancel, true)
  document.addEventListener('click', handleClick, true)
  document.addEventListener('focusout', handleFocusOut, true)
  document.addEventListener('change', handleChange, true)
  document.addEventListener('keydown', handleKeyDown, true)
  document.addEventListener('wheel', handleWheel, { capture: true, passive: false })
  document.addEventListener('scroll', handleDocumentScroll, true)
  document.addEventListener('contextmenu', handleContextMenu, true)
  window.addEventListener('resize', handleResize)
  window.addEventListener('blur', handleWindowBlur)
  document.addEventListener('visibilitychange', handleVisibilityChange)

  observer.observe(document.documentElement, {
    subtree: true,
    childList: true,
    characterData: true,
    attributes: true,
    attributeFilter: ['disabled', 'multiple', 'size', 'hidden', 'open', 'selected', 'label', 'value'],
  })

  enhanceTree(document)

  return () => {
    disposed = true
    if (reconcileRaf) window.cancelAnimationFrame(reconcileRaf)
    if (repositionRaf) window.cancelAnimationFrame(repositionRaf)
    observer.disconnect()
    document.removeEventListener('pointerdown', handlePointerDown, true)
    document.removeEventListener('mousedown', handleMouseDown, true)
    window.removeEventListener('pointermove', handlePointerMove, true)
    window.removeEventListener('pointerup', handlePointerUp, true)
    window.removeEventListener('pointercancel', handlePointerCancel, true)
    document.removeEventListener('click', handleClick, true)
    document.removeEventListener('focusout', handleFocusOut, true)
    document.removeEventListener('change', handleChange, true)
    document.removeEventListener('keydown', handleKeyDown, true)
    document.removeEventListener('wheel', handleWheel, true)
    document.removeEventListener('scroll', handleDocumentScroll, true)
    document.removeEventListener('contextmenu', handleContextMenu, true)
    window.removeEventListener('resize', handleResize)
    window.removeEventListener('blur', handleWindowBlur)
    document.removeEventListener('visibilitychange', handleVisibilityChange)
    for (const state of Array.from(instances.values())) destroyState(state)
    activeState = null
  }
}
