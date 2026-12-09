<script setup lang="ts">
const { conversations, selected, unread, select } = useWirechat()
</script>

<template>
  <div class="flex flex-col gap-1">
    <UButton
      v-for="conversation in conversations"
      :key="conversation.public_key"
      block
      color="neutral"
      :variant="conversation.public_key === selected ? 'soft' : 'ghost'"
      class="h-auto justify-start gap-3 rounded-lg px-3 py-3 text-left"
      @click="select(conversation.public_key)"
    >
      <UAvatar :alt="conversation.name" size="md" />
      <div class="min-w-0 flex-1">
        <div class="flex items-center justify-between gap-2">
          <span class="truncate font-medium">{{ conversation.name }}</span>
          <span class="shrink-0 text-xs text-muted">{{ formatTime(conversation.last_at) }}</span>
        </div>
        <p class="truncate text-sm font-normal text-muted">
          {{ conversation.last_message ?? 'Aucun message' }}
        </p>
      </div>
      <UBadge
        v-if="unread[conversation.public_key]"
        :label="unread[conversation.public_key]"
        size="sm"
      />
    </UButton>
  </div>
</template>
