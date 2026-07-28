type AudioWindow = Window & {
  webkitAudioContext?: typeof AudioContext
}

let audioContext: AudioContext | null = null
const feedbackTimers = new WeakMap<HTMLButtonElement, number>()

function playClickSound(): void {
  const AudioContextClass = window.AudioContext
    || (window as AudioWindow).webkitAudioContext
  if (!AudioContextClass) return
  audioContext ??= new AudioContextClass()
  if (audioContext.state === 'suspended') void audioContext.resume()

  const now = audioContext.currentTime
  const oscillator = audioContext.createOscillator()
  const gain = audioContext.createGain()
  oscillator.type = 'sine'
  oscillator.frequency.setValueAtTime(520, now)
  oscillator.frequency.exponentialRampToValueAtTime(760, now + 0.055)
  gain.gain.setValueAtTime(0.0001, now)
  gain.gain.exponentialRampToValueAtTime(0.026, now + 0.008)
  gain.gain.exponentialRampToValueAtTime(0.0001, now + 0.06)
  oscillator.connect(gain).connect(audioContext.destination)
  oscillator.start(now)
  oscillator.stop(now + 0.065)
}

function pulse(button: HTMLButtonElement): void {
  const previous = feedbackTimers.get(button)
  if (previous) window.clearTimeout(previous)
  button.classList.remove('button-feedback-pulse')
  void button.offsetWidth
  button.classList.add('button-feedback-pulse')
  feedbackTimers.set(button, window.setTimeout(() => {
    button.classList.remove('button-feedback-pulse')
    feedbackTimers.delete(button)
  }, 150))
}

export function installButtonFeedback(): () => void {
  const handleClick = (event: MouseEvent) => {
    const target = event.target
    if (!(target instanceof Element)) return
    const button = target.closest('button')
    if (!(button instanceof HTMLButtonElement) || button.disabled) return
    pulse(button)
    playClickSound()
  }
  document.addEventListener('click', handleClick, true)
  return () => document.removeEventListener('click', handleClick, true)
}
