export async function copyText(text: string) {
  const toast = useToast()
  await navigator.clipboard.writeText(text)
  toast.add({ title: 'Copié dans le presse-papiers', color: 'success', icon: 'i-lucide-check' })
}
