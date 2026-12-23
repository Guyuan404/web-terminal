export type AuthType = 'password' | 'key';

export interface AuthState {
  authenticated: boolean;
  username: string | null;
  csrf_token: string;
  setup_required?: boolean;
}

export interface HostItem {
  id: string;
  name: string;
  group_name: string;
  tags: string[];
  hostname: string;
  port: number;
  username: string;
  auth_type: AuthType;
  has_password: boolean;
  has_private_key: boolean;
  has_passphrase: boolean;
  notes: string;
  created_at: string;
  updated_at: string;
}

export interface HostUpsertPayload {
  name: string;
  group_name: string;
  tags: string[];
  hostname: string;
  port: number;
  username: string;
  auth_type: AuthType;
  password?: string;
  private_key?: string;
  passphrase?: string;
  notes: string;
}

export interface SnippetItem {
  id: string;
  name: string;
  command: string;
  category: string;
  description: string;
  created_at: string;
  updated_at: string;
}

export interface SnippetUpsertPayload {
  name: string;
  command: string;
  category: string;
  description: string;
}

export interface AppSettings {
  use_https: boolean;
  ssl_cert_path: string;
  ssl_key_path: string;
  terminal_font_size: number;
  theme: string;
  terminal_theme?: string;
}

export interface SftpEntry {
  name: string;
  path: string;
  is_dir: boolean;
  size: number;
  permissions: string;
  modified: number | null;
}

export interface SftpListResponse {
  current_path: string;
  entries: SftpEntry[];
}

export interface SftpReadResponse {
  path?: string;
  content: string;
  size: number;
  mtime: number | null;
  mode: number | string;
  encoding: string;
  is_binary: boolean;
  read_only?: boolean;
}

export interface SftpReadResult {
  content: string;
  savedContent: string;
  mtime: number | null;
  mode: string;
  encoding: string;
  size: number;
  readOnly: boolean;
}

export interface SftpWritePayload {
  path: string;
  content: string;
  expected_mtime: number | null;
  mode: string;
  encoding: string;
  create_backup: boolean;
}

export interface SftpWriteResponse {
  mtime?: number | null;
  size?: number;
  message?: string;
}

export interface ProbeResult {
  hostname: string;
  port: number;
  tcp_reachable: boolean;
  latency_ms: number | null;
  port_check: string;
  ping: string | null;
}

export type TabConnectionStatus = 'connecting' | 'connected' | 'disconnected' | 'error';

export interface QuickConnectConfig {
  hostname: string;
  port: number;
  username: string;
  auth_type: AuthType;
  password?: string;
  private_key?: string;
  passphrase?: string;
}

export interface TerminalTab {
  tabId: string;
  title: string;
  subtitle: string;
  hostId?: string;
  quickConfig?: QuickConnectConfig;
  status: TabConnectionStatus;
  sessionId?: string;
}

export interface TerminalSessionInfo {
  id: string;
  title: string;
  subtitle: string;
  host_id: string | null;
  status: TabConnectionStatus;
  created_at: number;
  last_active: number;
}

export interface EditorTab {
  tabId: string;
  hostId: string;
  hostName: string;
  path: string;
  name: string;
  content: string;
  savedContent: string;
  mtime: number | null;
  mode: string;
  encoding: string;
  size: number;
  loading: boolean;
  saving: boolean;
  error: string | null;
  readOnly: boolean;
}

export interface MonitorCpu {
  usage: number;
  cores: number[];
  load: number[];
  model: string;
}

export interface MonitorMemory {
  total: number;
  used: number;
  available: number;
  swap_total: number;
  swap_used: number;
}

export interface MonitorDisk {
  mount: string;
  device: string;
  fstype: string;
  total: number;
  used: number;
  avail: number;
}

export interface MonitorNet {
  name: string;
  rx_bytes: number;
  tx_bytes: number;
  rx_rate: number;
  tx_rate: number;
}

export interface MonitorProcess {
  pid: number;
  user: string;
  cpu: number;
  mem: number;
  rss: number;
  command: string;
}

export interface MonitorSnapshot {
  type: 'snapshot';
  timestamp: number;
  hostname: string;
  os: string;
  kernel: string;
  uptime_secs: number;
  cpu: MonitorCpu;
  memory: MonitorMemory;
  disks: MonitorDisk[];
  net: MonitorNet[];
  processes: MonitorProcess[];
}
