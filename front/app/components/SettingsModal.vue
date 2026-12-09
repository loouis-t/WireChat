<script setup lang="ts">
const open = defineModel<boolean>('open', { default: false })
const { profile, updateProfile, regenerateIdentity, detectPublicHost } = useWirechat()
const toast = useToast()

const state = reactive({
  display_name: '',
  interface_ip: '',
  public_host: '',
  base_port: 51820,
  coordinator_url: '',
  stun_server: ''
})
const confirming = ref(false)

watch(
  [profile, open],
  () => {
    if (profile.value) Object.assign(state, profile.value)
  },
  { immediate: true }
)

async function save() {
  const saved = await updateProfile({
    display_name: state.display_name.trim(),
    interface_ip: state.interface_ip.trim(),
    public_host: state.public_host.trim(),
    base_port: state.base_port,
    coordinator_url: state.coordinator_url.trim(),
    stun_server: state.stun_server.trim()
  })
  if (!saved) return
  open.value = false
  toast.add({ title: 'Paramètres enregistrés', color: 'success', icon: 'i-lucide-check' })
}

async function detect() {
  const host = await detectPublicHost()
  if (host) toast.add({ title: 'Adresse détectée', description: host, icon: 'i-lucide-radar' })
}

async function regenerate() {
  confirming.value = false
  if (!(await regenerateIdentity())) return
  toast.add({
    title: 'Identité régénérée',
    description: 'Repartagez votre configuration à vos contacts.',
    color: 'success',
    icon: 'i-lucide-check'
  })
}
</script>

<template>
  <UModal v-model:open="open" title="Paramètres" description="Tout est configuré automatiquement. Vous pouvez simplement choisir un pseudo.">
    <template #body>
      <UForm id="settings-form" :state="state" class="flex flex-col gap-5" @submit="save">
        <UFormField label="Pseudo" name="display_name" help="Affiché à vos contacts quand vous partagez votre configuration.">
          <UInput v-model="state.display_name" class="w-full" placeholder="Alice" />
        </UFormField>

        <UFormField label="Clé publique" help="Générée sur cet appareil. La clé privée n’en sort jamais.">
          <UInput :model-value="profile?.public_key ?? ''" readonly class="w-full">
            <template #trailing>
              <UButton icon="i-lucide-copy" color="neutral" variant="link" size="sm" aria-label="Copier" @click="copyText(profile?.public_key ?? '')" />
            </template>
          </UInput>
        </UFormField>

        <UCollapsible>
          <UButton label="Options avancées" color="neutral" variant="link" trailing-icon="i-lucide-chevron-down" class="px-0" />
          <template #content>
            <div class="flex flex-col gap-4 pt-4">
              <UFormField label="Adresse publique" name="public_host" help="Vide : détectée automatiquement.">
                <UInput v-model="state.public_host" class="w-full" placeholder="Détectée automatiquement">
                  <template #trailing>
                    <UButton label="Détecter" color="neutral" variant="link" size="sm" @click="detect" />
                  </template>
                </UInput>
              </UFormField>
              <UFormField label="Serveur de coordination" name="coordinator_url" help="Détecte votre IP publique et sert de serveur STUN.">
                <UInput v-model="state.coordinator_url" class="w-full" placeholder="http://serveur:49369" />
              </UFormField>
              <UFormField label="Serveur STUN" name="stun_server" help="Vide : le serveur de coordination, port UDP 49369. Sert à traverser les box sans ouvrir de port.">
                <UInput v-model="state.stun_server" class="w-full" placeholder="serveur:49369" />
              </UFormField>
              <UFormField label="Adresse WireGuard" name="interface_ip" help="Tirée au hasard. Elle doit seulement différer de celle de chaque contact.">
                <UInput v-model="state.interface_ip" class="w-full" />
              </UFormField>
              <UFormField label="Port de départ" name="base_port" help="Un port UDP par contact, à partir de celui-ci.">
                <UInputNumber v-model="state.base_port" :min="1024" :max="65535" :increment="false" :decrement="false" class="w-full" />
              </UFormField>
              <UButton label="Régénérer mon identité" icon="i-lucide-refresh-cw" color="error" variant="outline" class="self-start" @click="confirming = true" />
            </div>
          </template>
        </UCollapsible>
      </UForm>

      <ConfirmModal
        v-model:open="confirming"
        title="Régénérer votre identité ?"
        description="Une nouvelle clé et une nouvelle adresse WireGuard seront créées. Vos contacts ne pourront plus vous joindre tant qu’ils n’auront pas importé votre nouvelle configuration."
        label="Régénérer"
        @confirm="regenerate"
      />
    </template>

    <template #footer>
      <UButton label="Annuler" color="neutral" variant="outline" @click="open = false" />
      <UButton type="submit" form="settings-form" label="Enregistrer" icon="i-lucide-save" />
    </template>
  </UModal>
</template>
