export default defineNuxtPlugin(async () => {
  await useWirechat().start()
})
