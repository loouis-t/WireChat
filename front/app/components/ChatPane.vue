<script setup lang="ts">
const { current, messages, send, removePeer, refreshEndpoint, setEndpoint, profile } =
  useWirechat()
const { share } = useDialogs()

const draft = ref('')
const editingEndpoint = ref(false)
const endpoint = ref('')
const deleting = ref(false)

const items = computed(() =>
  messages.value.map(message => ({
    id: String(message.id),
    role: message.outgoing ? ('user' as const) : ('assistant' as const),
    parts: [{ type: 'text' as const, text: message.content }],
    metadata: { delivered: message.delivered, time: formatTime(message.timestamp) }
  }))
)

const menu = computed(() => [
  [
    {
      label: 'Chercher l’adresse sur le serveur',
      icon: 'i-lucide-refresh-cw',
      disabled: !profile.value?.coordinator_url,
      onSelect: () => refreshEndpoint(current.value!.public_key)
    },
    {
      label: 'Envoyer ma configuration',
      icon: 'i-lucide-qr-code',
      onSelect: () => share(current.value!.public_key)
    },
    {
      label: 'Modifier l’adresse',
      icon: 'i-lucide-pencil',
      onSelect: () => {
        endpoint.value = current.value!.endpoint
        editingEndpoint.value = true
      }
    }
  ],
  [
    {
      label: 'Supprimer le contact',
      icon: 'i-lucide-trash-2',
      color: 'error' as const,
      onSelect: () => {
        deleting.value = true
      }
    }
  ]
])

async function submit() {
  const text = draft.value.trim()
  if (!text) return
  draft.value = ''
  await send(text)
}

async function saveEndpoint() {
  if (await setEndpoint(current.value!.public_key, endpoint.value)) editingEndpoint.value = false
}

async function confirmDelete() {
  deleting.value = false
  await removePeer(current.value!.public_key)
}

const chat = useTemplateRef<{ scrollToBottom: (smooth?: boolean) => void; isAtBottom: boolean }>('chat')

watch(
  () => [current.value?.public_key, messages.value.at(-1)?.id] as const,
  ([key], [previousKey, previousLast]) => {
    const follow = key !== previousKey || chat.value?.isAtBottom || messages.value.at(-1)?.outgoing
    if (follow) nextTick(() => chat.value?.scrollToBottom(previousLast !== undefined && key === previousKey))
  }
)

const meta = (message: { metadata?: unknown }) =>
  message.metadata as { delivered: boolean; time: string }
</script>

<template>
  <UDashboardPanel v-if="current" id="chat">
    <template #header>
      <UDashboardNavbar :title="current.name">
        <template #leading>
          <UDashboardSidebarToggle />
          <UAvatar :alt="current.name" size="sm" />
        </template>
        <template #right>
          <UDropdownMenu :items="menu">
            <UButton
              icon="i-lucide-ellipsis-vertical"
              color="neutral"
              variant="ghost"
              aria-label="Actions"
            />
          </UDropdownMenu>
        </template>
      </UDashboardNavbar>
    </template>

    <template #body>
      <UChatMessages
        ref="chat"
        :messages="items"
        :user="{ side: 'right', variant: 'solid' }"
        :assistant="{ side: 'left', variant: 'soft' }"
      >
        <template #actions="{ message }">
          <span class="flex items-center gap-1 text-xs text-muted">
            {{ meta(message).time }}
            <UIcon
              v-if="message.role === 'user'"
              :name="meta(message).delivered ? 'i-lucide-check-check' : 'i-lucide-clock'"
              class="size-3.5"
            />
          </span>
        </template>
      </UChatMessages>
    </template>

    <template #footer>
      <UChatPrompt v-model="draft" placeholder="Écrire un message…" @submit="submit">
        <UChatPromptSubmit />
      </UChatPrompt>
    </template>
  </UDashboardPanel>

  <UModal v-model:open="editingEndpoint" title="Adresse du contact" description="Hôte et port UDP du contact, par exemple example.org:51820.">
    <template #body>
      <UFormField label="Adresse">
        <UInput v-model="endpoint" class="w-full" placeholder="example.org:51820" @keydown.enter="saveEndpoint" />
      </UFormField>
    </template>
    <template #footer>
      <UButton label="Annuler" color="neutral" variant="outline" @click="editingEndpoint = false" />
      <UButton label="Enregistrer" @click="saveEndpoint" />
    </template>
  </UModal>

  <ConfirmModal
    v-model:open="deleting"
    title="Supprimer le contact ?"
    description="La conversation et ses messages seront supprimés de cet appareil."
    label="Supprimer"
    @confirm="confirmDelete"
  />
</template>
