import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { Conversation, Invite, Message, Peer, Profile } from '~/types/wirechat'

export function useWirechat() {
  const toast = useToast()
  const profile = useState<Profile | null>('wc-profile', () => null)
  const conversations = useState<Conversation[]>('wc-conversations', () => [])
  const messages = useState<Message[]>('wc-messages', () => [])
  const unread = useState<Record<string, number>>('wc-unread', () => ({}))
  const selected = useState<string | null>('wc-selected', () => null)

  const current = computed(() =>
    conversations.value.find(conversation => conversation.public_key === selected.value)
  )
  const unreadTotal = computed(() => Object.values(unread.value).reduce((a, b) => a + b, 0))

  async function call<T>(command: string, args?: Record<string, unknown>) {
    try {
      return await invoke<T>(command, args)
    } catch (error) {
      toast.add({
        title: 'Erreur',
        description: String(error),
        color: 'error',
        icon: 'i-lucide-circle-alert'
      })
    }
  }

  async function refreshConversations() {
    conversations.value = (await call<Conversation[]>('conversations')) ?? conversations.value
  }

  async function setProfile(command: string, args?: Record<string, unknown>) {
    const next = await call<Profile>(command, args)
    if (next) profile.value = next
    return next
  }

  async function select(peerKey: string | null) {
    selected.value = peerKey
    messages.value = []
    if (!peerKey) return
    unread.value[peerKey] = 0
    const loaded = (await call<Message[]>('messages', { peerKey })) ?? []
    if (selected.value === peerKey) messages.value = loaded
  }

  function upsert(message: Message) {
    if (message.peer_key === selected.value) {
      const index = messages.value.findIndex(known => known.id === message.id)
      if (index >= 0) {
        const delivered = messages.value[index]!.delivered || message.delivered
        messages.value[index] = { ...message, delivered }
      } else {
        messages.value.push(message)
      }
    } else if (!message.outgoing) {
      unread.value[message.peer_key] = (unread.value[message.peer_key] ?? 0) + 1
    }
    return refreshConversations()
  }

  async function send(content: string) {
    if (!selected.value) return
    const message = await call<Message>('send_message', { peerKey: selected.value, content })
    if (message) await upsert(message)
  }

  const updateProfile = (update: Omit<Profile, 'public_key'>) =>
    setProfile('update_profile', { profile: update })
  const regenerateIdentity = () => setProfile('regenerate_identity')

  const detectPublicHost = () => call<string>('detect_public_host')

  async function addPeer(invite: Invite) {
    const peer = await call<Peer>('add_peer', { invite })
    if (!peer) return
    await refreshConversations()
    await select(peer.public_key)
    return peer
  }

  async function removePeer(peerKey: string) {
    await call('remove_peer', { peerKey })
    await select(null)
    await refreshConversations()
  }

  async function updatePeer(command: string, args: Record<string, unknown>) {
    const peer = await call<Peer>(command, args)
    if (peer) await refreshConversations()
    return peer
  }

  const setEndpoint = (peerKey: string, endpoint: string) =>
    updatePeer('set_endpoint', { peerKey, endpoint })
  const refreshEndpoint = (peerKey: string) => updatePeer('refresh_endpoint', { peerKey })

  const parseInvite = (text: string) => call<Invite>('parse_invite', { text })
  const myInvite = (peerKey?: string) => call<string>('my_invite', { peerKey })

  async function start() {
    await listen<Message>('message', event => upsert(event.payload))
    await Promise.all([setProfile('profile'), refreshConversations()])
  }

  return {
    profile,
    conversations,
    messages,
    unread,
    selected,
    current,
    unreadTotal,
    select,
    send,
    updateProfile,
    regenerateIdentity,
    detectPublicHost,
    addPeer,
    removePeer,
    setEndpoint,
    refreshEndpoint,
    parseInvite,
    myInvite,
    start
  }
}
