export function useDialogs() {
  const replyTo = useState<string | null>('wc-reply', () => null)
  const sharing = useState('wc-sharing', () => false)

  function share(peerKey?: string) {
    replyTo.value = peerKey ?? null
    sharing.value = true
  }

  return {
    adding: useState('wc-adding', () => false),
    settings: useState('wc-settings', () => false),
    replyTo,
    sharing,
    share
  }
}
