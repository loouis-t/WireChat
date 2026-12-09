const time = new Intl.DateTimeFormat([], { hour: '2-digit', minute: '2-digit' })

export function formatTime(timestamp: string | null) {
  return timestamp ? time.format(new Date(timestamp)) : ''
}
