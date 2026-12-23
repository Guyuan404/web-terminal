import type {
  AppSettings,
  AuthState,
  HostItem,
  HostUpsertPayload,
  ProbeResult,
  SftpListResponse,
  SftpReadResponse,
  SftpWritePayload,
  SftpWriteResponse,
  SnippetItem,
  SnippetUpsertPayload,
  TerminalSessionInfo,
} from './types';

let csrfToken = '';

export function setCsrfToken(token: string) {
  csrfToken = token;
}

export function getCsrfToken(): string {
  return csrfToken;
}

export class ApiError extends Error {
  status: number;
  code?: string;

  constructor(message: string, status: number, code?: string) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
    this.code = code;
  }
}

function parseBody(text: string, status: number): unknown {
  try {
    return text ? JSON.parse(text) : null;
  } catch {
    return { error: text || `HTTP ${status}` };
  }
}

async function request<T>(url: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers);
  const method = (init.method || 'GET').toUpperCase();
  if (method !== 'GET' && method !== 'HEAD' && csrfToken) {
    headers.set('X-CSRFToken', csrfToken);
  }
  if (init.body && !(init.body instanceof FormData) && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }

  const res = await fetch(url, {
    ...init,
    headers,
    credentials: 'same-origin',
  });

  const text = await res.text();
  const data = parseBody(text, res.status);

  if (!res.ok) {
    const obj = typeof data === 'object' && data !== null ? (data as Record<string, unknown>) : null;
    const errMsg = obj && 'error' in obj ? String(obj.error) : `请求失败 (${res.status})`;
    const code = obj && typeof obj.code === 'string' ? obj.code : undefined;
    throw new ApiError(errMsg, res.status, code);
  }

  return data as T;
}

export interface SftpUploadOptions {
  overwrite?: boolean;
  /** 远端文件名（默认使用 file.name，冲突重命名时用于覆盖目标名） */
  name?: string;
  onProgress?: (loaded: number, total: number) => void;
  signal?: AbortSignal;
}

export const api = {
  // Auth
  async getMe(): Promise<AuthState> {
    const data = await request<AuthState>('/api/auth/me');
    setCsrfToken(data.csrf_token);
    return data;
  },
  async login(username: string, password: string): Promise<AuthState> {
    const data = await request<AuthState>('/api/auth/login', {
      method: 'POST',
      body: JSON.stringify({ username, password }),
    });
    setCsrfToken(data.csrf_token);
    return data;
  },
  async setup(username: string, password: string): Promise<AuthState> {
    const data = await request<AuthState>('/api/auth/setup', {
      method: 'POST',
      body: JSON.stringify({ username, password }),
    });
    setCsrfToken(data.csrf_token);
    return data;
  },
  async logout(): Promise<AuthState> {
    const data = await request<AuthState>('/api/auth/logout', {
      method: 'POST',
    });
    setCsrfToken(data.csrf_token);
    return data;
  },

  // Hosts
  async listHosts(): Promise<HostItem[]> {
    const data = await request<{ hosts: HostItem[] }>('/api/hosts');
    return data.hosts;
  },
  async createHost(payload: HostUpsertPayload): Promise<HostItem> {
    const data = await request<{ host: HostItem }>('/api/hosts', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
    return data.host;
  },
  async updateHost(id: string, payload: HostUpsertPayload): Promise<HostItem> {
    const data = await request<{ host: HostItem }>(`/api/hosts/${encodeURIComponent(id)}`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    });
    return data.host;
  },
  async deleteHost(id: string): Promise<void> {
    await request(`/api/hosts/${encodeURIComponent(id)}`, { method: 'DELETE' });
  },
  async testSavedHost(id: string): Promise<ProbeResult> {
    return request<ProbeResult>(`/api/hosts/${encodeURIComponent(id)}/test`, {
      method: 'POST',
    });
  },
  async testConnection(hostname: string, port: number): Promise<ProbeResult> {
    return request<ProbeResult>('/api/test_connection', {
      method: 'POST',
      body: JSON.stringify({ hostname, port, include_ping: false }),
    });
  },

  // Snippets
  async listSnippets(): Promise<SnippetItem[]> {
    const data = await request<{ snippets: SnippetItem[] }>('/api/snippets');
    return data.snippets;
  },
  async createSnippet(payload: SnippetUpsertPayload): Promise<SnippetItem> {
    const data = await request<{ snippet: SnippetItem }>('/api/snippets', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
    return data.snippet;
  },
  async updateSnippet(id: string, payload: SnippetUpsertPayload): Promise<SnippetItem> {
    const data = await request<{ snippet: SnippetItem }>(
      `/api/snippets/${encodeURIComponent(id)}`,
      {
        method: 'PUT',
        body: JSON.stringify(payload),
      },
    );
    return data.snippet;
  },
  async deleteSnippet(id: string): Promise<void> {
    await request(`/api/snippets/${encodeURIComponent(id)}`, { method: 'DELETE' });
  },

  // SFTP
  async sftpList(hostId: string, path?: string): Promise<SftpListResponse> {
    const q = path ? `?path=${encodeURIComponent(path)}` : '';
    return request<SftpListResponse>(`/api/sftp/${encodeURIComponent(hostId)}/list${q}`);
  },
  sftpDownloadUrl(hostId: string, path: string): string {
    return `/api/sftp/${encodeURIComponent(hostId)}/download?path=${encodeURIComponent(path)}`;
  },
  async sftpUpload(hostId: string, dirPath: string, files: FileList | File[]): Promise<void> {
    const form = new FormData();
    Array.from(files).forEach((f) => form.append('file', f, f.name));
    await request(
      `/api/sftp/${encodeURIComponent(hostId)}/upload?path=${encodeURIComponent(dirPath)}`,
      {
        method: 'POST',
        body: form,
      },
    );
  },
  sftpUploadFile(
    hostId: string,
    dirPath: string,
    file: File,
    options: SftpUploadOptions = {},
  ): Promise<void> {
    return new Promise<void>((resolve, reject) => {
      if (options.signal?.aborted) {
        reject(new ApiError('已取消', 0, 'aborted'));
        return;
      }
      const name = options.name ?? file.name;
      const overwrite = options.overwrite ? 'true' : 'false';
      const url = `/api/sftp/${encodeURIComponent(hostId)}/upload_stream?path=${encodeURIComponent(
        dirPath,
      )}&name=${encodeURIComponent(name)}&overwrite=${overwrite}`;
      const xhr = new XMLHttpRequest();
      xhr.open('POST', url);
      xhr.setRequestHeader('Content-Type', 'application/octet-stream');
      if (csrfToken) xhr.setRequestHeader('X-CSRFToken', csrfToken);

      const onAbort = () => xhr.abort();
      options.signal?.addEventListener('abort', onAbort, { once: true });

      xhr.upload.onprogress = (e) => {
        const total = e.lengthComputable && e.total > 0 ? e.total : file.size;
        options.onProgress?.(e.loaded, total);
      };
      xhr.onload = () => {
        options.signal?.removeEventListener('abort', onAbort);
        const data = parseBody(xhr.responseText, xhr.status);
        if (xhr.status >= 200 && xhr.status < 300) {
          resolve();
          return;
        }
        const obj =
          typeof data === 'object' && data !== null ? (data as Record<string, unknown>) : null;
        const msg = obj && 'error' in obj ? String(obj.error) : `上传失败 (${xhr.status})`;
        const code = obj && typeof obj.code === 'string' ? obj.code : undefined;
        reject(new ApiError(msg, xhr.status, code));
      };
      xhr.onerror = () => {
        options.signal?.removeEventListener('abort', onAbort);
        reject(new ApiError('网络错误，上传失败', 0, 'network'));
      };
      xhr.onabort = () => {
        options.signal?.removeEventListener('abort', onAbort);
        reject(new ApiError('已取消', 0, 'aborted'));
      };
      xhr.send(file);
    });
  },
  async sftpRead(hostId: string, path: string): Promise<SftpReadResponse> {
    return request<SftpReadResponse>(
      `/api/sftp/${encodeURIComponent(hostId)}/read?path=${encodeURIComponent(path)}`,
    );
  },
  async sftpWrite(
    hostId: string,
    payload: SftpWritePayload,
  ): Promise<SftpWriteResponse> {
    const modeNum = (() => {
      if (payload.mode == null) return null;
      if (typeof payload.mode === 'number') return payload.mode;
      const s = String(payload.mode).trim();
      return /^[0-7]{3,4}$/.test(s) ? parseInt(s, 8) : null;
    })();
    const body = {
      path: payload.path,
      content: payload.content,
      expected_mtime: payload.expected_mtime,
      mode: modeNum,
      encoding: payload.encoding,
      create_backup: payload.create_backup,
    };
    return request<SftpWriteResponse>(`/api/sftp/${encodeURIComponent(hostId)}/write`, {
      method: 'PUT',
      body: JSON.stringify(body),
    });
  },
  async sftpMkdir(hostId: string, path: string): Promise<void> {
    await request(`/api/sftp/${encodeURIComponent(hostId)}/mkdir`, {
      method: 'POST',
      body: JSON.stringify({ path }),
    });
  },
  async sftpRename(hostId: string, oldPath: string, newPath: string): Promise<void> {
    await request(`/api/sftp/${encodeURIComponent(hostId)}/rename`, {
      method: 'POST',
      body: JSON.stringify({ old_path: oldPath, new_path: newPath }),
    });
  },
  async sftpDelete(hostId: string, path: string, isDir: boolean): Promise<void> {
    await request(
      `/api/sftp/${encodeURIComponent(hostId)}/entry?path=${encodeURIComponent(path)}&is_dir=${isDir}`,
      { method: 'DELETE' },
    );
  },

  // Terminal sessions
  async listTerminalSessions(): Promise<TerminalSessionInfo[]> {
    const data = await request<{ sessions: TerminalSessionInfo[] }>('/api/terminal/sessions');
    return data.sessions;
  },
  async closeTerminalSession(sessionId: string): Promise<void> {
    await request(`/api/terminal/sessions/${encodeURIComponent(sessionId)}`, {
      method: 'DELETE',
    });
  },

  // Settings
  async getSettings(): Promise<AppSettings> {
    return request<AppSettings>('/api/settings');
  },
  async updateTheme(theme: string): Promise<{ settings: AppSettings; message: string }> {
    return request('/api/settings/theme', {
      method: 'PUT',
      body: JSON.stringify({ theme }),
    });
  },
  async updateHttps(enabled: boolean): Promise<{ settings: AppSettings; message: string }> {
    return request('/api/settings/https', {
      method: 'PUT',
      body: JSON.stringify({ enabled }),
    });
  },
  async updateSsl(
    certPath: string,
    keyPath: string,
  ): Promise<{ settings: AppSettings; message: string }> {
    return request('/api/settings/ssl', {
      method: 'PUT',
      body: JSON.stringify({ certPath, keyPath }),
    });
  },
  async updateTerminalSettings(
    terminal_font_size: number,
    terminal_theme: string,
  ): Promise<{ settings: AppSettings; message: string }> {
    return request('/api/settings/terminal', {
      method: 'PUT',
      body: JSON.stringify({ terminal_font_size, terminal_theme }),
    });
  },
};
