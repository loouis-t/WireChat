export interface Peer {
  public_key: string
  name: string
  endpoint: string
}

export interface Conversation extends Peer {
  last_message: string | null
  last_at: string | null
}

export interface Message {
  id: number
  peer_key: string
  outgoing: boolean
  content: string
  timestamp: string
  delivered: boolean
}

export interface Profile {
  display_name: string
  interface_ip: string
  public_host: string
  base_port: number
  coordinator_url: string
  stun_server: string
  public_key: string
}

export interface Invite {
  name: string
  public_key: string
  endpoint: string
  allowed_ip: string
  port?: number
  bind_port?: number
}
