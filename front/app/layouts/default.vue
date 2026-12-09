<script setup lang="ts">
const { profile, selected, conversations } = useWirechat()
const { adding, sharing, settings, share } = useDialogs()
const colorMode = useColorMode()

const menuOpen = ref(false)
watch(selected, () => {
  menuOpen.value = false
})

const appearance = (value: 'light' | 'dark' | 'system', label: string, icon: string) => ({
  label,
  icon,
  type: 'checkbox' as const,
  checked: colorMode.preference === value,
  onSelect: (event: Event) => {
    event.preventDefault()
    colorMode.preference = value
  }
})

const menu = computed(() => [
  [
    { label: 'Partager ma configuration', icon: 'i-lucide-qr-code', onSelect: () => share() },
    { label: 'Paramètres', icon: 'i-lucide-settings', onSelect: () => (settings.value = true) }
  ],
  [
    {
      label: 'Apparence',
      icon: 'i-lucide-sun-moon',
      children: [
        appearance('light', 'Clair', 'i-lucide-sun'),
        appearance('dark', 'Sombre', 'i-lucide-moon'),
        appearance('system', 'Système', 'i-lucide-monitor')
      ]
    }
  ]
])
</script>

<template>
  <UDashboardGroup unit="rem">
    <UDashboardSidebar
      v-model:open="menuOpen"
      resizable
      :default-size="22"
      :min-size="18"
      :max-size="32"
      :ui="{ footer: 'border-t border-default' }"
    >
      <template #header>
        <div class="flex w-full items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <UAvatar src="/logo.svg" alt="WireChat" size="sm" />
            <span class="font-semibold">WireChat</span>
          </div>
          <UButton icon="i-lucide-user-plus" label="Nouveau" size="sm" @click="adding = true" />
        </div>
      </template>

      <template #default>
        <ConversationList v-if="conversations.length" />
        <UEmpty
          v-else
          icon="i-lucide-users"
          title="Aucun contact"
          description="Importez la configuration WireGuard d’un contact pour commencer."
        />
      </template>

      <template #footer>
        <UDropdownMenu :items="menu" :content="{ align: 'start' }" :ui="{ content: 'w-60' }">
          <UButton block color="neutral" variant="ghost" class="h-auto justify-start px-2 py-2">
            <UUser
              :name="profile?.display_name || 'Mon profil'"
              :description="profile?.interface_ip"
              :avatar="{ icon: 'i-lucide-circle-user-round' }"
              size="sm"
              class="text-left"
            />
            <template #trailing>
              <UIcon name="i-lucide-chevrons-up-down" class="ml-auto size-4 text-muted" />
            </template>
          </UButton>
        </UDropdownMenu>
      </template>
    </UDashboardSidebar>

    <slot />

    <NewConversation v-model:open="adding" />
    <ShareModal v-model:open="sharing" />
    <SettingsModal v-model:open="settings" />
  </UDashboardGroup>
</template>
