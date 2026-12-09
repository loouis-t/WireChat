<script setup lang="ts">
const { current } = useWirechat()
const { adding } = useDialogs()
</script>

<template>
  <ChatPane v-if="current" />
  <UDashboardPanel v-else id="placeholder">
    <template #header>
      <UDashboardNavbar />
    </template>
    <template #body>
      <UEmpty
        icon="i-lucide-message-circle"
        title="Sélectionnez une conversation"
        :actions="[{ label: 'Nouveau contact', icon: 'i-lucide-user-plus', onClick: () => (adding = true) }]"
        class="h-full"
      />
    </template>
  </UDashboardPanel>
</template>
