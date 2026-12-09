<script setup lang="ts">
defineProps<{ title: string; description: string; label: string }>()
const open = defineModel<boolean>('open', { default: false })
const emit = defineEmits<{ confirm: [] }>()
</script>

<template>
  <UModal v-model:open="open" :title="title" :description="description">
    <template #footer>
      <UButton label="Annuler" color="neutral" variant="outline" @click="open = false" />
      <UButton :label="label" color="error" @click="emit('confirm')" />
    </template>
  </UModal>
</template>
