const RANGE_SELECTOR = 'input[type="range"]'

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value))
}

export function updateRangeProgress(input: HTMLInputElement): void {
  if (input.type !== 'range') return
  const rawMin = Number.parseFloat(input.min)
  const rawMax = Number.parseFloat(input.max)
  const rawValue = Number.parseFloat(input.value)
  const min = Number.isFinite(rawMin) ? rawMin : 0
  const max = Number.isFinite(rawMax) ? rawMax : 100
  const value = Number.isFinite(rawValue) ? rawValue : min
  const span = max - min
  const ratio = span <= 0
    ? (value >= max ? 1 : 0)
    : clamp((value - min) / span, 0, 1)
  input.style.setProperty('--sm-range-progress', `${(ratio * 100).toFixed(2)}%`)
}

function updateTree(root: ParentNode): void {
  if (root instanceof HTMLInputElement && root.type === 'range') {
    updateRangeProgress(root)
    return
  }
  root.querySelectorAll<HTMLInputElement>(RANGE_SELECTOR).forEach(updateRangeProgress)
}

export function installRangeProgress(): () => void {
  const updateTarget = (target: EventTarget | null) => {
    if (target instanceof HTMLInputElement && target.type === 'range') {
      updateRangeProgress(target)
    }
  }

  const handleRangeEvent = (event: Event) => {
    updateTarget(event.target)
  }

  const handleReset = (event: Event) => {
    const form = event.target
    if (!(form instanceof HTMLFormElement)) return
    queueMicrotask(() => {
      if (form.isConnected) updateTree(form)
    })
  }

  document.addEventListener('input', handleRangeEvent, true)
  document.addEventListener('change', handleRangeEvent, true)
  document.addEventListener('reset', handleReset, true)

  const observer = new MutationObserver((records) => {
    for (const record of records) {
      if (record.type === 'childList') {
        record.addedNodes.forEach((node) => {
          if (node instanceof Element) updateTree(node)
        })
      } else if (
        record.type === 'attributes'
        && record.target instanceof HTMLInputElement
        && record.target.type === 'range'
      ) {
        updateRangeProgress(record.target)
      }
    }
  })
  observer.observe(document.documentElement, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ['min', 'max', 'step', 'value', 'type'],
  })

  updateTree(document)

  // Property assignments such as `range.value = 2` do not emit input/change
  // or mutate the value attribute. Keep the painted track in sync while
  // delegating all native value behaviour to the original setter.
  const prototype = HTMLInputElement.prototype
  const descriptor = Object.getOwnPropertyDescriptor(prototype, 'value')
  let restoreSetter: (() => void) | null = null
  if (descriptor?.get && descriptor.set) {
    const nativeSet = descriptor.set
    Object.defineProperty(prototype, 'value', {
      configurable: true,
      enumerable: descriptor.enumerable,
      get: descriptor.get,
      set(this: HTMLInputElement, value: string) {
        nativeSet.call(this, value)
        if (this.type === 'range') updateRangeProgress(this)
      },
    })
    restoreSetter = () => {
      Object.defineProperty(prototype, 'value', descriptor)
    }
  }

  return () => {
    observer.disconnect()
    document.removeEventListener('input', handleRangeEvent, true)
    document.removeEventListener('change', handleRangeEvent, true)
    document.removeEventListener('reset', handleReset, true)
    restoreSetter?.()
    document.querySelectorAll<HTMLInputElement>(RANGE_SELECTOR).forEach((input) => {
      input.style.removeProperty('--sm-range-progress')
    })
  }
}
