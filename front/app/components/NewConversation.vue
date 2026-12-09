<script setup lang="ts">
import { QrcodeStream, type DetectedBarcode } from 'vue-qrcode-reader'
import type { Invite } from '~/types/wirechat'

const open = defineModel<boolean>('open', { default: false })
const { parseInvite, addPeer } = useWirechat()
const { share } = useDialogs()
const toast = useToast()

const tab = ref('file')
const invite = ref<Invite | null>(null)
const file = ref<File | null>(null)
const pasted = ref('')

const tabs = [
  { label: 'Fichier', icon: 'i-lucide-file-text', slot: 'file' as const, value: 'file' },
  { label: 'QR code', icon: 'i-lucide-scan-line', slot: 'qr' as const, value: 'qr' },
  { label: 'Coller', icon: 'i-lucide-clipboard-paste', slot: 'paste' as const, value: 'paste' }
]

async function read(text: string) {
  invite.value = (await parseInvite(text)) ?? null
}

watch(file, async selected => {
  if (selected) await read(await selected.text())
})

function onDetect(codes: DetectedBarcode[]) {
  const text = codes[0]?.rawValue
  if (text) read(text)
}

function onCameraError(error: Error) {
  toast.add({
    title: 'Caméra indisponible',
    description: error.message,
    color: 'error',
    icon: 'i-lucide-camera-off'
  })
}

async function confirm() {
  const peer = invite.value && (await addPeer(invite.value))
  if (!peer) return
  open.value = false
  share(peer.public_key)
}

watch(open, isOpen => {
  if (isOpen) return
  invite.value = null
  file.value = null
  pasted.value = ''
  tab.value = 'file'
})
</script>

<template>
  <UModal
    v-model:open="open"
    title="Nouveau contact"
    description="Importez la configuration WireGuard que votre contact vous a partagée."
  >
    <template #body>
      <UTabs v-if="!invite" v-model="tab" :items="tabs" class="w-full">
        <template #file>
          <UFileUpload
            v-model="file"
            accept=".conf,.txt"
            label="Déposez un fichier .conf"
            description="ou cliquez pour en choisir un"
            class="min-h-40"
          />
        </template>
        <template #qr>
          <div class="aspect-video overflow-hidden rounded-lg bg-elevated">
            <QrcodeStream v-if="tab === 'qr'" @detect="onDetect" @error="onCameraError" />
          </div>
        </template>
        <template #paste>
          <div class="flex flex-col gap-3">
            <UTextarea v-model="pasted" :rows="7" class="w-full" placeholder="[Peer]&#10;PublicKey = …" />
            <UButton label="Lire la configuration" :disabled="!pasted.trim()" @click="read(pasted)" />
          </div>
        </template>
      </UTabs>

      <div v-else class="flex flex-col gap-4">
        <UFormField label="Nom">
          <UInput v-model="invite.name" class="w-full" />
        </UFormField>
        <UFormField label="Adresse (hôte:port)">
          <UInput v-model="invite.endpoint" class="w-full" />
        </UFormField>
        <UFormField label="Adresse WireGuard">
          <UInput :model-value="invite.allowed_ip" class="w-full" disabled />
        </UFormField>
        <UFormField label="Clé publique">
          <UInput :model-value="invite.public_key" class="w-full" disabled />
        </UFormField>
      </div>
    </template>

    <template #footer>
      <UButton label="Annuler" color="neutral" variant="outline" @click="open = false" />
      <UButton v-if="invite" label="Retour" color="neutral" variant="ghost" @click="invite = null" />
      <UButton v-if="invite" label="Ajouter" icon="i-lucide-user-plus" @click="confirm" />
    </template>
  </UModal>
</template>
