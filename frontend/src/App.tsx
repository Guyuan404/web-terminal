import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Code2,
  FileCode2,
  FolderOpen,
  Gauge,
  KeyRound,
  PanelLeft,
  Plus,
  X,
} from 'lucide-react';
import { ApiError, api } from './api';
import { ConfirmDialog } from './components/ConfirmDialog';
import { EditorPane } from './components/EditorPane';
import { HostModal } from './components/HostModal';
import { LoginScreen } from './components/LoginScreen';
import { MonitorDrawer } from './components/MonitorDrawer';
import { QuickConnectModal } from './components/QuickConnectModal';
import { SettingsModal } from './components/SettingsModal';
import { SftpDrawer } from './components/SftpDrawer';
import { Sidebar } from './components/Sidebar';
import { SnippetsDrawer } from './components/SnippetsDrawer';
import {
  TerminalPane,
  type SessionAttachedInfo,
  type TerminalPaneHandle,
} from './components/TerminalPane';
import { DEFAULT_THEME_ID, applyTheme, getStoredTheme, isThemeId } from './themes';
import type {
  AppSettings,
  AuthState,
  EditorTab,
  HostItem,
  QuickConnectConfig,
  SftpEntry,
  SnippetItem,
  TabConnectionStatus,
  TerminalTab,
} from './types';

interface Toast {
  id: number;
  message: string;
  tone: 'success' | 'error';
}

function pickNeighbor(
  removedId: string,
  terminals: TerminalTab[],
  editors: EditorTab[],
): string | null {
  const order = [...terminals.map((t) => t.tabId), ...editors.map((t) => t.tabId)];
  const idx = order.indexOf(removedId);
  const remaining = order.filter((id) => id !== removedId);
  if (remaining.length === 0) return null;
  return remaining[Math.max(0, Math.min(idx - 1, remaining.length - 1))] ?? remaining[0];
}

export default function App() {
  const [auth, setAuth] = useState<AuthState | null>(null);
  const [hosts, setHosts] = useState<HostItem[]>([]);
  const [snippets, setSnippets] = useState<SnippetItem[]>([]);
  const [settings, setSettings] = useState<AppSettings>({
    use_https: false,
    ssl_cert_path: 'certs/cert.pem',
    ssl_key_path: 'certs/key.pem',
    terminal_font_size: 14,
    theme: DEFAULT_THEME_ID,
  });
  const [theme, setTheme] = useState<string>(() => getStoredTheme());

  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [mobileSidebarOpen, setMobileSidebarOpen] = useState(false);
  const [tabs, setTabs] = useState<TerminalTab[]>([]);
  const [editorTabs, setEditorTabs] = useState<EditorTab[]>([]);
  const [activeTabId, setActiveTabId] = useState<string | null>(null);
  const [sftpHost, setSftpHost] = useState<HostItem | null>(null);
  const [monitorHost, setMonitorHost] = useState<HostItem | null>(null);
  const [showSnippets, setShowSnippets] = useState(false);

  const [hostModalOpen, setHostModalOpen] = useState(false);
  const [editingHost, setEditingHost] = useState<HostItem | null>(null);
  const [quickConnectOpen, setQuickConnectOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [confirmRequest, setConfirmRequest] = useState<{
    title: string;
    message: string;
    confirmLabel: string;
    cancelLabel: string;
    tone: 'danger' | 'default';
  } | null>(null);
  const confirmResolverRef = useRef<((ok: boolean) => void) | null>(null);

  const askConfirm = useCallback(
    (opts: {
      title: string;
      message: string;
      confirmLabel?: string;
      cancelLabel?: string;
      tone?: 'danger' | 'default';
    }) => {
      return new Promise<boolean>((resolve) => {
        confirmResolverRef.current?.(false);
        confirmResolverRef.current = resolve;
        setConfirmRequest({
          title: opts.title,
          message: opts.message,
          confirmLabel: opts.confirmLabel ?? '确定',
          cancelLabel: opts.cancelLabel ?? '取消',
          tone: opts.tone ?? 'default',
        });
      });
    },
    [],
  );

  const settleConfirm = useCallback((ok: boolean) => {
    setConfirmRequest(null);
    const resolve = confirmResolverRef.current;
    confirmResolverRef.current = null;
    resolve?.(ok);
  }, []);

  const paneRefs = useRef<Record<string, TerminalPaneHandle | null>>({});
  const tabCounterRef = useRef(1);
  const editorCounterRef = useRef(1);
  const toastCounterRef = useRef(1);
  const editorTabsRef = useRef<EditorTab[]>([]);
  const activeTabIdRef = useRef<string | null>(null);
  const savingIdsRef = useRef<Set<string>>(new Set());
  const restoreAttemptedRef = useRef(false);
  editorTabsRef.current = editorTabs;
  activeTabIdRef.current = activeTabId;

  // Apply & persist theme whenever it changes
  useEffect(() => {
    applyTheme(theme);
  }, [theme]);

  const notify = useCallback((message: string, tone: 'success' | 'error' = 'success') => {
    const id = toastCounterRef.current++;
    setToasts((prev) => [...prev, { id, message, tone }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, 3500);
  }, []);

  const refreshWorkspaceData = useCallback(async () => {
    try {
      const [h, s, cfg] = await Promise.all([
        api.listHosts(),
        api.listSnippets(),
        api.getSettings(),
      ]);
      setHosts(h);
      setSnippets(s);
      setSettings(cfg);
      // Server theme is authoritative after login
      if (isThemeId(cfg.theme)) {
        setTheme(cfg.theme);
      }
    } catch (err) {
      notify(err instanceof Error ? err.message : '加载数据失败', 'error');
    }
  }, [notify]);

  const restoreTerminalSessions = useCallback(async () => {
    if (restoreAttemptedRef.current) return;
    restoreAttemptedRef.current = true;
    try {
      const sessions = await api.listTerminalSessions();
      if (sessions.length === 0) return;
      const restored: TerminalTab[] = sessions.map((s) => ({
        tabId: s.id,
        title: s.title,
        subtitle: s.subtitle,
        hostId: s.host_id ?? undefined,
        sessionId: s.id,
        status: s.status,
      }));
      setTabs((prev) => {
        if (prev.length === 0) return restored;
        const existing = new Set(prev.map((t) => t.sessionId).filter(Boolean));
        const extra = restored.filter((r) => !existing.has(r.tabId));
        return extra.length > 0 ? [...prev, ...extra] : prev;
      });
      setActiveTabId((prev) => prev ?? restored[0].tabId);
    } catch {
      restoreAttemptedRef.current = false;
      notify('恢复终端会话失败', 'error');
    }
  }, [notify]);

  useEffect(() => {
    api
      .getMe()
      .then((me) => {
        setAuth(me);
        if (me.authenticated) {
          refreshWorkspaceData();
          restoreTerminalSessions();
        }
      })
      .catch(() => {
        setAuth({
          authenticated: false,
          username: null,
          csrf_token: '',
          setup_required: false,
        });
      });
  }, [refreshWorkspaceData, restoreTerminalSessions]);

  const selectTheme = useCallback(
    async (themeId: string) => {
      if (!isThemeId(themeId)) return;
      const previous = theme;
      setTheme(themeId);
      try {
        const res = await api.updateTheme(themeId);
        setSettings(res.settings);
        if (isThemeId(res.settings.theme)) setTheme(res.settings.theme);
        notify(res.message || '主题已更新', 'success');
      } catch (err) {
        setTheme(previous);
        notify(err instanceof Error ? err.message : '保存主题失败', 'error');
      }
    },
    [theme, notify],
  );

  const existingGroups = useMemo(() => {
    const set = new Set<string>(['默认分组']);
    hosts.forEach((h) => set.add(h.group_name));
    return Array.from(set).sort();
  }, [hosts]);

  const openHostTab = (host: HostItem) => {
    const tabId = `tab-${tabCounterRef.current++}`;
    const nextTab: TerminalTab = {
      tabId,
      title: host.name,
      subtitle: `${host.username}@${host.hostname}:${host.port}`,
      hostId: host.id,
      status: 'connecting',
    };
    setTabs((prev) => [...prev, nextTab]);
    setActiveTabId(tabId);
  };

  const openQuickConnectTab = (cfg: QuickConnectConfig) => {
    const tabId = `tab-${tabCounterRef.current++}`;
    const nextTab: TerminalTab = {
      tabId,
      title: `${cfg.username}@${cfg.hostname}`,
      subtitle: `${cfg.hostname}:${cfg.port}`,
      quickConfig: cfg,
      status: 'connecting',
    };
    setTabs((prev) => [...prev, nextTab]);
    setActiveTabId(tabId);
  };

  const closeTab = (tabId: string) => {
    const closing = tabs.find((t) => t.tabId === tabId);
    if (closing?.sessionId) {
      void api.closeTerminalSession(closing.sessionId).catch(() => {});
    }
    const nextTabs = tabs.filter((t) => t.tabId !== tabId);
    setTabs(nextTabs);
    delete paneRefs.current[tabId];
    if (activeTabId === tabId) {
      setActiveTabId(pickNeighbor(tabId, nextTabs, editorTabs));
    }
  };

  const handleStatusChange = useCallback((tabId: string, status: TabConnectionStatus) => {
    setTabs((prev) => prev.map((t) => (t.tabId === tabId ? { ...t, status } : t)));
  }, []);

  const handleSessionAttached = useCallback((tabId: string, info: SessionAttachedInfo) => {
    setTabs((prev) =>
      prev.map((t) =>
        t.tabId === tabId
          ? {
              ...t,
              sessionId: info.session_id,
              title: info.title || t.title,
              subtitle: info.subtitle || t.subtitle,
              hostId: info.host_id ?? t.hostId,
              status: info.status,
            }
          : t,
      ),
    );
  }, []);

  const openSftpFor = (host: HostItem | null) => {
    if (host && sftpHost?.id === host.id) {
      setSftpHost(null);
      return;
    }
    setShowSnippets(false);
    setMonitorHost(null);
    setSftpHost(host);
  };

  const openMonitorFor = (host: HostItem | null) => {
    if (host && monitorHost?.id === host.id) {
      setMonitorHost(null);
      return;
    }
    setShowSnippets(false);
    setSftpHost(null);
    setMonitorHost(host);
  };

  // ---- Editor tabs ----

  const openEditorTab = useCallback(
    async (host: HostItem, entry: SftpEntry) => {
      const existing = editorTabsRef.current.find(
        (t) => t.hostId === host.id && t.path === entry.path,
      );
      if (existing) {
        setActiveTabId(existing.tabId);
        return;
      }
      try {
        const res = await api.sftpRead(host.id, entry.path);
        if (res.is_binary) {
          notify('二进制文件不能在线编辑，请下载查看', 'error');
          return;
        }
        const existingAfter = editorTabsRef.current.find(
          (t) => t.hostId === host.id && t.path === entry.path,
        );
        if (existingAfter) {
          setActiveTabId(existingAfter.tabId);
          return;
        }
        const tabId = `editor-${editorCounterRef.current++}`;
        const content = res.content ?? '';
        const nextTab: EditorTab = {
          tabId,
          hostId: host.id,
          hostName: host.name,
          path: entry.path,
          name: entry.name,
          content,
          savedContent: content,
          mtime: res.mtime ?? null,
          mode:
            typeof res.mode === 'number'
              ? (res.mode & 0o7777).toString(8).padStart(4, '0')
              : String(res.mode || entry.permissions || '0644').trim() || '0644',
          encoding: res.encoding || 'utf-8',
          size: res.size ?? entry.size,
          loading: false,
          saving: false,
          error: null,
          readOnly: Boolean(res.read_only),
        };
        editorTabsRef.current = [...editorTabsRef.current, nextTab];
        setEditorTabs((prev) => [...prev, nextTab]);
        setActiveTabId(tabId);
      } catch (err) {
        notify(err instanceof Error ? err.message : '读取文件失败', 'error');
      }
    },
    [notify],
  );

  const closeEditorTab = async (tabId: string) => {
    const tab = editorTabsRef.current.find((t) => t.tabId === tabId);
    if (!tab) return;
    if (tab.content !== tab.savedContent) {
      const ok = await askConfirm({
        title: '关闭未保存的文件',
        message: `"${tab.name}" 有未保存的修改，确定关闭吗？`,
        confirmLabel: '关闭',
        tone: 'danger',
      });
      if (!ok) return;
    }
    const nextEditors = editorTabsRef.current.filter((t) => t.tabId !== tabId);
    editorTabsRef.current = nextEditors;
    setEditorTabs(nextEditors);
    if (activeTabIdRef.current === tabId) {
      setActiveTabId(pickNeighbor(tabId, tabs, nextEditors));
    }
  };

  const handleEditorChange = useCallback((tabId: string, content: string) => {
    setEditorTabs((prev) =>
      prev.map((t) => (t.tabId === tabId && t.content !== content ? { ...t, content } : t)),
    );
  }, []);

  const saveEditor = useCallback(
    async (tabId: string) => {
      const tab = editorTabsRef.current.find((t) => t.tabId === tabId);
      if (!tab || tab.saving || tab.readOnly) return;
      if (savingIdsRef.current.has(tabId)) return;
      savingIdsRef.current.add(tabId);

      const contentSnapshot = tab.content;
      const patch = (p: Partial<EditorTab>) => {
        setEditorTabs((prev) =>
          prev.map((t) => (t.tabId === tabId ? { ...t, ...p } : t)),
        );
      };

      patch({ saving: true, error: null });

      const doWrite = (expectedMtime: number | null) =>
        api.sftpWrite(tab.hostId, {
          path: tab.path,
          content: contentSnapshot,
          expected_mtime: expectedMtime,
          mode: tab.mode,
          encoding: tab.encoding,
          create_backup: false,
        });

      try {
        let res;
        try {
          res = await doWrite(tab.mtime);
        } catch (err) {
          if (err instanceof ApiError && err.status === 409 && err.code === 'conflict') {
            const overwrite = await askConfirm({
              title: '远端文件已被修改',
              message: '远端文件已被修改，是否覆盖？',
              confirmLabel: '覆盖',
              tone: 'danger',
            });
            if (!overwrite) {
              patch({ saving: false });
              return;
            }
            const latest = await api.sftpRead(tab.hostId, tab.path);
            res = await doWrite(latest.mtime ?? null);
          } else {
            throw err;
          }
        }
        const size = res.size ?? new Blob([contentSnapshot]).size;
        patch({
          saving: false,
          savedContent: contentSnapshot,
          mtime: res.mtime ?? tab.mtime,
          size,
          error: null,
        });
        notify(res.message || '已保存', 'success');
      } catch (err) {
        const msg = err instanceof Error ? err.message : '保存失败';
        patch({ saving: false, error: msg });
        notify(msg, 'error');
      } finally {
        savingIdsRef.current.delete(tabId);
      }
    },
    [notify, askConfirm],
  );

  // Global Ctrl+S fallback for active editor tab
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== 's') return;
      if (e.defaultPrevented) return;
      const id = activeTabIdRef.current;
      if (!id) return;
      if (!editorTabsRef.current.some((t) => t.tabId === id)) return;
      e.preventDefault();
      void saveEditor(id);
    };
    window.addEventListener('keydown', handler);
    return () => window.removeEventListener('keydown', handler);
  }, [saveEditor]);

  // ---- Hosts & snippets ----

  const handleDeleteHost = async (host: HostItem) => {
    const ok = await askConfirm({
      title: '删除主机',
      message: `确定删除主机 "${host.name}" 吗？`,
      confirmLabel: '删除',
      tone: 'danger',
    });
    if (!ok) return;
    try {
      await api.deleteHost(host.id);
      setSftpHost((prev) => (prev?.id === host.id ? null : prev));
      setMonitorHost((prev) => (prev?.id === host.id ? null : prev));
      notify(`已删除主机 ${host.name}`, 'success');
      refreshWorkspaceData();
    } catch (err) {
      notify(err instanceof Error ? err.message : '删除失败', 'error');
    }
  };

  const handleTestHost = async (host: HostItem) => {
    try {
      const res = await api.testSavedHost(host.id);
      notify(`${host.name}: ${res.port_check}`, res.tcp_reachable ? 'success' : 'error');
    } catch (err) {
      notify(err instanceof Error ? err.message : '探测失败', 'error');
    }
  };

  const handleRunSnippet = (command: string, execute: boolean) => {
    const id = activeTabIdRef.current;
    if (!id) return;
    const pane = paneRefs.current[id];
    if (pane) {
      pane.sendCommand(command, execute);
      notify(execute ? '命令已发送' : '命令已粘贴', 'success');
    }
  };

  const handleLogout = async () => {
    try {
      const next = await api.logout();
      setTabs([]);
      setEditorTabs([]);
      editorTabsRef.current = [];
      setActiveTabId(null);
      setSftpHost(null);
      setMonitorHost(null);
      setShowSnippets(false);
      restoreAttemptedRef.current = false;
      setAuth(next);
    } catch (err) {
      notify(err instanceof Error ? err.message : '退出失败', 'error');
    }
  };

  if (auth === null) {
    return (
      <div className="flex h-full w-full items-center justify-center bg-bg text-sm text-dim">
        正在加载...
      </div>
    );
  }

  if (!auth.authenticated) {
    return (
      <LoginScreen
        setupRequired={auth.setup_required === true}
        onSuccess={(next) => {
          setAuth(next);
          refreshWorkspaceData();
          restoreTerminalSessions();
        }}
      />
    );
  }

  const activeTerminalTab = tabs.find((t) => t.tabId === activeTabId) ?? null;
  const activeHostForDrawer = activeTerminalTab?.hostId
    ? (hosts.find((h) => h.id === activeTerminalTab.hostId) ?? null)
    : null;
  const hasWorkspace = tabs.length > 0 || editorTabs.length > 0;
  const hasActiveTerminal = activeTerminalTab !== null && activeTerminalTab.status === 'connected';

  return (
    <div className="flex h-full w-full overflow-hidden bg-bg text-fg">
      {/* Left Host Explorer Sidebar */}
      <Sidebar
        username={auth.username ?? 'admin'}
        hosts={hosts}
        collapsed={sidebarCollapsed}
        mobileOpen={mobileSidebarOpen}
        onMobileClose={() => setMobileSidebarOpen(false)}
        onConnectHost={(h) => {
          openHostTab(h);
          setMobileSidebarOpen(false);
        }}
        onOpenSftp={(h) => {
          openSftpFor(h);
          setMobileSidebarOpen(false);
        }}
        onAddHost={() => {
          setEditingHost(null);
          setHostModalOpen(true);
          setMobileSidebarOpen(false);
        }}
        onEditHost={(h) => {
          setEditingHost(h);
          setHostModalOpen(true);
          setMobileSidebarOpen(false);
        }}
        onDeleteHost={handleDeleteHost}
        onTestHost={handleTestHost}
        onOpenQuickConnect={() => {
          setQuickConnectOpen(true);
          setMobileSidebarOpen(false);
        }}
        onToggleSnippets={() => {
          setSftpHost(null);
          setMonitorHost(null);
          setShowSnippets((v) => !v);
          setMobileSidebarOpen(false);
        }}
        onOpenSettings={() => {
          setSettingsOpen(true);
          setMobileSidebarOpen(false);
        }}
        onLogout={() => {
          setMobileSidebarOpen(false);
          handleLogout();
        }}
      />

      {/* Main Workbench Area */}
      <div className="flex min-w-0 flex-1 flex-col">
        {/* Top Multi-Tab Bar */}
        <header className="flex h-11 shrink-0 items-center border-b border-line bg-elev px-2">
          <button
            onClick={() => setMobileSidebarOpen(true)}
            title="打开主机列表"
            className="mr-1 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-dim transition hover:bg-hover hover:text-fg md:hidden"
          >
            <PanelLeft className="h-4 w-4" />
          </button>
          <button
            onClick={() => setSidebarCollapsed((v) => !v)}
            title={sidebarCollapsed ? '展开侧边栏' : '收起侧边栏'}
            className="mr-1.5 hidden rounded-lg p-1.5 text-dim transition hover:bg-hover hover:text-fg md:flex"
          >
            <PanelLeft className="h-4 w-4" />
          </button>

          <div className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto">
            {tabs.map((tab) => {
              const isActive = tab.tabId === activeTabId;
              return (
                <div
                  key={tab.tabId}
                  onClick={() => setActiveTabId(tab.tabId)}
                  className={`group flex max-w-[140px] shrink-0 cursor-pointer items-center gap-1.5 rounded-lg border px-2 py-1.5 text-xs transition sm:max-w-[220px] sm:gap-2 sm:px-2.5 ${
                    isActive
                      ? 'border-accent-ring bg-selected text-fg'
                      : 'border-transparent bg-transparent text-dim hover:bg-hover hover:text-fg'
                  }`}
                >
                  <span
                    className={`h-2 w-2 shrink-0 rounded-full ${
                      tab.status === 'connected'
                        ? 'bg-ok'
                        : tab.status === 'connecting'
                          ? 'animate-pulse bg-warn'
                          : 'bg-danger'
                    }`}
                  />
                  <span className="truncate font-medium">{tab.title}</span>
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      closeTab(tab.tabId);
                    }}
                    className="ml-auto shrink-0 rounded p-1.5 text-faint opacity-100 transition hover:bg-hover hover:text-fg sm:p-0.5 sm:opacity-60 sm:group-hover:opacity-100"
                  >
                    <X className="h-3 w-3" />
                  </button>
                </div>
              );
            })}

            {editorTabs.map((tab) => {
              const isActive = tab.tabId === activeTabId;
              const dirty = tab.content !== tab.savedContent;
              return (
                <div
                  key={tab.tabId}
                  onClick={() => setActiveTabId(tab.tabId)}
                  title={`${tab.hostName}: ${tab.path}`}
                  className={`group flex max-w-[140px] shrink-0 cursor-pointer items-center gap-1.5 rounded-lg border px-2 py-1.5 text-xs transition sm:max-w-[220px] sm:gap-2 sm:px-2.5 ${
                    isActive
                      ? 'border-accent-ring bg-selected text-fg'
                      : 'border-transparent bg-transparent text-dim hover:bg-hover hover:text-fg'
                  }`}
                >
                  <FileCode2 className="h-3.5 w-3.5 shrink-0 text-accent" />
                  <span
                    className={`truncate font-medium ${dirty ? 'text-fg' : ''}`}
                  >
                    {tab.name}
                  </span>
                  {dirty && (
                    <span
                      title="未保存的修改"
                      className="h-1.5 w-1.5 shrink-0 rounded-full bg-warn"
                    />
                  )}
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      void closeEditorTab(tab.tabId);
                    }}
                    className="ml-auto shrink-0 rounded p-1.5 text-faint opacity-100 transition hover:bg-hover hover:text-fg sm:p-0.5 sm:opacity-60 sm:group-hover:opacity-100"
                  >
                    <X className="h-3 w-3" />
                  </button>
                </div>
              );
            })}

            <button
              onClick={() => setQuickConnectOpen(true)}
              title="新建临时 SSH 标签页"
              className="ml-1 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-dim transition hover:bg-hover hover:text-fg sm:h-7 sm:w-7"
            >
              <Plus className="h-4 w-4" />
            </button>
          </div>

          {/* Right drawer toggles */}
          <div className="ml-1 flex shrink-0 items-center gap-1 sm:ml-2">
            {activeHostForDrawer && (
              <button
                onClick={() => openSftpFor(activeHostForDrawer)}
                title="SFTP 文件"
                className={`flex h-8 items-center gap-1.5 rounded-lg px-2 text-xs transition sm:h-auto sm:px-2.5 sm:py-1.5 ${
                  sftpHost
                    ? 'bg-accent-soft text-accent'
                    : 'text-dim hover:bg-hover hover:text-fg'
                }`}
              >
                <FolderOpen className="h-3.5 w-3.5" />
                <span className="hidden sm:inline">SFTP</span>
              </button>
            )}
            {activeHostForDrawer && (
              <button
                onClick={() => openMonitorFor(activeHostForDrawer)}
                title="监控"
                className={`flex h-8 items-center gap-1.5 rounded-lg px-2 text-xs transition sm:h-auto sm:px-2.5 sm:py-1.5 ${
                  monitorHost
                    ? 'bg-accent-soft text-accent'
                    : 'text-dim hover:bg-hover hover:text-fg'
                }`}
              >
                <Gauge className="h-3.5 w-3.5" />
                <span className="hidden sm:inline">监控</span>
              </button>
            )}
            <button
              onClick={() => {
                setSftpHost(null);
                setMonitorHost(null);
                setShowSnippets((v) => !v);
              }}
              title="命令片段"
              className={`flex h-8 items-center gap-1.5 rounded-lg px-2 text-xs transition sm:h-auto sm:px-2.5 sm:py-1.5 ${
                showSnippets
                  ? 'bg-accent-soft text-accent'
                  : 'text-dim hover:bg-hover hover:text-fg'
              }`}
            >
              <Code2 className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">片段</span>
            </button>
          </div>
        </header>

        {/* Workspace body: Persistent Terminal/Editor Panes + Optional Right Drawer */}
        <div className="flex min-h-0 flex-1 overflow-hidden">
          <main className="relative flex min-w-0 flex-1 flex-col bg-bg">
            {!hasWorkspace ? (
              <div className="flex flex-1 flex-col items-center justify-center overflow-y-auto p-4 sm:p-8">
                <div className="w-full max-w-2xl">
                  <div className="mb-6 text-center sm:mb-8">
                    <h2 className="text-lg font-semibold text-fg sm:text-xl">欢迎使用 Web Terminal</h2>
                    <p className="mt-1.5 text-sm text-dim">
                      从左侧主机列表点一台连上，或者用下面的入口开始
                    </p>
                  </div>

                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                    <button
                      onClick={() => {
                        setEditingHost(null);
                        setHostModalOpen(true);
                      }}
                      className="flex flex-col items-start rounded-xl border border-line bg-elev p-4 text-left transition hover:border-accent-ring hover:bg-hover"
                    >
                      <div className="text-sm font-medium text-fg">添加主机</div>
                    </button>

                    <button
                      onClick={() => setQuickConnectOpen(true)}
                      className="flex flex-col items-start rounded-xl border border-line bg-elev p-4 text-left transition hover:border-accent-ring hover:bg-hover"
                    >
                      <div className="text-sm font-medium text-fg">临时连接</div>
                    </button>

                    <button
                      onClick={() => {
                        setSftpHost(null);
                        setMonitorHost(null);
                        setShowSnippets(true);
                      }}
                      className="flex flex-col items-start rounded-xl border border-line bg-elev p-4 text-left transition hover:border-accent-ring hover:bg-hover"
                    >
                      <div className="text-sm font-medium text-fg">命令片段</div>
                    </button>
                  </div>

                  {hosts.length > 0 && (
                      <div className="mt-8 grid grid-cols-1 gap-2 sm:grid-cols-2">
                        {hosts.slice(0, 6).map((h) => (
                          <button
                            key={h.id}
                            onClick={() => openHostTab(h)}
                            className="flex items-center justify-between rounded-xl border border-line bg-elev px-3.5 py-2.5 text-left transition hover:border-accent-ring hover:bg-hover"
                          >
                            <div className="min-w-0">
                              <div className="flex items-center gap-1.5 text-xs font-medium text-fg">
                                <span className="truncate">{h.name}</span>
                                {h.auth_type === 'key' && (
                                  <KeyRound className="h-3 w-3 text-warn" />
                                )}
                              </div>
                              <div className="mt-0.5 truncate font-mono text-[11px] text-faint">
                                {h.username}@{h.hostname}:{h.port}
                              </div>
                            </div>
                            <span className="ml-2 shrink-0 rounded-md bg-accent-soft px-2 py-1 text-[11px] font-medium text-accent">
                              连接
                            </span>
                          </button>
                        ))}
                      </div>
                  )}

                </div>
              </div>
            ) : (
              <>
                {tabs.map((tab) => (
                  <TerminalPane
                    key={tab.tabId}
                    ref={(el) => {
                      paneRefs.current[tab.tabId] = el;
                    }}
                    tabId={tab.tabId}
                    isActive={tab.tabId === activeTabId}
                    hostId={tab.hostId}
                    quickConfig={tab.quickConfig}
                    sessionId={tab.sessionId}
                    fontSize={settings.terminal_font_size}
                    themeId={theme}
                    onStatusChange={handleStatusChange}
                    onSessionAttached={handleSessionAttached}
                    onOpenSftp={
                      tab.hostId
                        ? () => {
                            const target = hosts.find((h) => h.id === tab.hostId) ?? null;
                            openSftpFor(target);
                          }
                        : undefined
                    }
                  />
                ))}
                {editorTabs.map((tab) => (
                  <EditorPane
                    key={tab.tabId}
                    tab={tab}
                    themeId={theme}
                    isActive={tab.tabId === activeTabId}
                    onChange={handleEditorChange}
                    onSave={saveEditor}
                    onClose={closeEditorTab}
                    onNotify={notify}
                  />
                ))}
              </>
            )}
          </main>

          {sftpHost && (
            <SftpDrawer
              host={sftpHost}
              onClose={() => setSftpHost(null)}
              onNotify={notify}
              onOpenEditor={openEditorTab}
            />
          )}

          {monitorHost && (
            <MonitorDrawer
              host={monitorHost}
              onClose={() => setMonitorHost(null)}
              onNotify={notify}
            />
          )}

          {showSnippets && (
            <SnippetsDrawer
              snippets={snippets}
              hasActiveTerminal={hasActiveTerminal}
              onRunSnippet={handleRunSnippet}
              onChanged={refreshWorkspaceData}
              onClose={() => setShowSnippets(false)}
              onNotify={notify}
            />
          )}
        </div>
      </div>

      {/* Modals */}
      {hostModalOpen && (
        <HostModal
          host={editingHost}
          existingGroups={existingGroups}
          onClose={() => setHostModalOpen(false)}
          onSaved={refreshWorkspaceData}
          onNotify={notify}
        />
      )}

      {quickConnectOpen && (
        <QuickConnectModal
          onClose={() => setQuickConnectOpen(false)}
          onConnect={openQuickConnectTab}
        />
      )}

      {settingsOpen && (
        <SettingsModal
          settings={{ ...settings, theme }}
          onUpdated={setSettings}
          onClose={() => setSettingsOpen(false)}
          onNotify={notify}
          onSelectTheme={selectTheme}
        />
      )}

      {confirmRequest && (
        <ConfirmDialog
          title={confirmRequest.title}
          message={confirmRequest.message}
          confirmLabel={confirmRequest.confirmLabel}
          cancelLabel={confirmRequest.cancelLabel}
          tone={confirmRequest.tone}
          onConfirm={() => settleConfirm(true)}
          onCancel={() => settleConfirm(false)}
        />
      )}

      {/* Toast stack */}
      <div className="pointer-events-none fixed bottom-[calc(1rem+env(safe-area-inset-bottom))] right-4 z-50 flex max-w-[calc(100vw-2rem)] flex-col gap-2">
        {toasts.map((t) => (
          <div
            key={t.id}
            className={`pointer-events-auto rounded-lg border bg-elev px-3.5 py-2 text-xs shadow-xl backdrop-blur-md ${
              t.tone === 'error'
                ? 'border-danger/50 text-danger'
                : 'border-ok/50 text-ok'
            }`}
          >
            {t.message}
          </div>
        ))}
      </div>
    </div>
  );
}
