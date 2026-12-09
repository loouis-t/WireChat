<script setup lang="ts">
import QrcodeVue from 'qrcode.vue'

const open = defineModel<boolean>('open', { default: false })
const { profile, conversations, myInvite } = useWirechat()
const { settings, replyTo } = useDialogs()

const contact = computed(() =>
  conversations.value.find(conversation => conversation.public_key === replyTo.value)
)

const invite = ref<string | null>(null)

async function load() {
  invite.value = null
  invite.value = (await myInvite(replyTo.value ?? undefined)) ?? ''
}

function openSettings() {
  open.value = false
  settings.value = true
}

watch([open, profile], ([isOpen]) => {
  if (isOpen) load()
  else replyTo.value = null
})
</script>

<template>
  <UModal
    v-model:open="open"
    :title="contact ? `Ma configuration pour ${contact.name}` : 'Ma configuration'"
    :description="
      contact
        ? 'Dernière étape : montrez ce QR code à ce contact, ou envoyez-lui la configuration. Sans elle, il ne pourra pas vous joindre.'
        : 'Faites scanner ce QR code ou envoyez la configuration à votre contact. Elle est à usage unique.'
    "
  >
    <template #body>
      <div class="flex flex-col items-center gap-4">
        <USkeleton v-if="invite === null" class="size-72 rounded-lg" />
        <UAlert
          v-else-if="!invite"
          color="warning"
          variant="subtle"
          icon="i-lucide-triangle-alert"
          title="Adresse publique introuvable"
          description="Renseignez-la dans les paramètres, ou configurez un serveur de coordination pour la détecter."
          :actions="[{ label: 'Ouvrir les paramètres', color: 'neutral', variant: 'outline', onClick: openSettings }]"
        />
        <template v-else>
          <QrcodeVue :value="invite" :size="260" level="M" background="#ffffff" foreground="#000000" class="rounded-lg bg-white p-3" />
          <UTextarea :model-value="invite" readonly :rows="6" class="w-full font-mono text-xs" />
        </template>
      </div>
    </template>

    <template #footer>
      <UButton label="Fermer" color="neutral" variant="outline" @click="open = false" />
      <UButton v-if="invite" label="Copier la configuration" icon="i-lucide-copy" @click="copyText(invite)" />
    </template>
  </UModal>
</template>
