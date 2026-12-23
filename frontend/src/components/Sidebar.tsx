import { useMemo, useState } from 'react';
import {
  Activity,
  ChevronDown,
  ChevronRight,
  Code2,
  FolderOpen,
  KeyRound,
  LogOut,
  Pencil,
  Plus,
  Search,
  Server,
  Settings,
  Trash2,
  Zap,
} from 'lucide-react';
import type { HostItem } from '../types';

interface Props {
  username: string;
  hosts: HostItem[];
  collapsed: boolean;
  mobileOpen: boolean;
  onMobileClose: () => void;
  onConnectHost: (host: HostItem) => void;
  onOpenSftp: (host: HostItem) => void;
  onAddHost: () => void;
  onEditHost: (host: HostItem) => void;
  onDeleteHost: (host: HostItem) => void;
  onTestHost: (host: HostItem) => void;
  onOpenQuickConnect: () => void;
  onToggleSnippets: () => void;
  onOpenSettings: () => void;
  onLogout: () => void;
}

export function Sidebar({
  username,
  hosts,
  collapsed,
  mobileOpen,
  onMobileClose,
  onConnectHost,
  onOpenSftp,
  onAddHost,
  onEditHost,
  onDeleteHost,
  onTestHost,
  onOpenQuickConnect,
  onToggleSnippets,
  onOpenSettings,
  onLogout,
}: Props) {
  const [query, setQuery] = useState('');
  const [selectedTag, setSelectedTag] = useState<string | null>(null);
  const [collapsedGroups, setCollapsedGroups] = useState<Record<string, boolean>>({});

  const allTags = useMemo(() => {
    const set = new Set<string>();
    hosts.forEach((h) => h.tags.forEach((t) => set.add(t)));
    return Array.from(set).sort();
  }, [hosts]);

  const groupedHosts = useMemo(() => {
    const q = query.trim().toLowerCase();
    const filtered = hosts.filter((h) => {
      if (selectedTag && !h.tags.includes(selectedTag)) return false;
      if (!q) return true;
      return (
        h.name.toLowerCase().includes(q) ||
        h.hostname.toLowerCase().includes(q) ||
        h.username.toLowerCase().includes(q) ||
        h.group_name.toLowerCase().includes(q) ||
        h.tags.some((t) => t.toLowerCase().includes(q))
      );
    });

    const groups = new Map<string, HostItem[]>();
    for (const h of filtered) {
      const g = h.group_name || '默认分组';
      const arr = groups.get(g) ?? [];
      arr.push(h);
      groups.set(g, arr);
    }
    return Array.from(groups.entries());
  }, [hosts, query, selectedTag]);

  return (
    <>
      {mobileOpen && (
        <div
          className="fixed inset-0 z-30 bg-scrim md:hidden"
          onClick={onMobileClose}
        />
      )}
      <aside
        className={`fixed inset-y-0 left-0 z-40 flex h-full w-[82vw] max-w-[300px] shrink-0 flex-col border-r border-line bg-elev pt-[env(safe-area-inset-top)] pb-[env(safe-area-inset-bottom)] transition-transform duration-200 md:relative md:inset-auto md:z-auto md:h-full md:w-72 md:max-w-none md:translate-x-0 md:pt-0 md:pb-0 md:transition-none ${
          mobileOpen ? 'translate-x-0' : '-translate-x-full'
        } ${collapsed ? 'md:hidden' : ''}`}
      >
      {/* Brand header */}
      <div className="flex items-center justify-between border-b border-line px-4 py-3">
        <div className="flex items-center gap-2.5">
          <div className="flex h-7 w-7 items-center justify-center rounded-lg border border-accent-ring bg-accent-soft font-mono text-[11px] font-bold text-accent">
            &gt;_
          </div>
          <div className="text-sm font-semibold leading-none text-fg">Web Terminal</div>
        </div>
        <button
          onClick={onAddHost}
          title="新增主机"
          className="flex h-8 w-8 items-center justify-center rounded-lg bg-accent-soft text-accent transition hover:bg-accent hover:text-white sm:h-7 sm:w-7"
        >
          <Plus className="h-4 w-4" />
        </button>
      </div>

      {/* Search & quick actions */}
      <div className="space-y-2.5 border-b border-line p-3">
        <div className="relative">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-faint" />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="搜索主机、IP、分组或标签..."
            className="w-full rounded-lg border border-line bg-bg py-2 pl-8 pr-3 text-xs text-fg placeholder-faint outline-none transition focus:border-accent sm:py-1.5"
          />
        </div>

        <div className="grid grid-cols-2 gap-1.5">
          <button
            onClick={onOpenQuickConnect}
            className="flex items-center justify-center gap-1.5 rounded-lg border border-line bg-elev2 px-2.5 py-1.5 text-xs text-dim transition hover:border-accent-ring hover:text-fg"
          >
            <Zap className="h-3.5 w-3.5 text-warn" />
            临时连接
          </button>
          <button
            onClick={onToggleSnippets}
            className="flex items-center justify-center gap-1.5 rounded-lg border border-line bg-elev2 px-2.5 py-1.5 text-xs text-dim transition hover:border-accent-ring hover:text-fg"
          >
            <Code2 className="h-3.5 w-3.5 text-accent" />
            命令片段
          </button>
        </div>

        {allTags.length > 0 && (
          <div className="flex flex-wrap gap-1 pt-0.5">
            {selectedTag && (
              <button
                onClick={() => setSelectedTag(null)}
                className="rounded-md bg-hover px-2 py-0.5 text-[11px] text-dim hover:text-fg"
              >
                全部 ×
              </button>
            )}
            {allTags.map((tag) => (
              <button
                key={tag}
                onClick={() => setSelectedTag(selectedTag === tag ? null : tag)}
                className={`rounded-md px-2 py-0.5 text-[11px] transition ${
                  selectedTag === tag
                    ? 'bg-accent text-white'
                    : 'bg-accent-soft text-dim hover:bg-hover hover:text-fg'
                }`}
              >
                #{tag}
              </button>
            ))}
          </div>
        )}
      </div>

      {/* Host groups list */}
      <div className="flex-1 overflow-y-auto p-2">
        {groupedHosts.length === 0 ? (
          <div className="flex flex-col items-center justify-center px-4 py-12 text-center">
            <Server className="mb-2.5 h-8 w-8 text-faint" />
            <p className="text-xs font-medium text-dim">
              {hosts.length === 0 ? '还没有主机' : '没有匹配的主机'}
            </p>
            {hosts.length === 0 && (
              <button
                onClick={onAddHost}
                className="mt-3 rounded-lg bg-accent-soft px-3 py-1.5 text-xs font-medium text-accent hover:bg-hover"
              >
                + 添加主机
              </button>
            )}
          </div>
        ) : (
          <div className="space-y-2">
            {groupedHosts.map(([groupName, items]) => {
              const isCollapsed = !!collapsedGroups[groupName];
              return (
                <div key={groupName}>
                  <button
                    onClick={() =>
                      setCollapsedGroups((prev) => ({ ...prev, [groupName]: !prev[groupName] }))
                    }
                    className="flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-[11px] font-semibold uppercase tracking-wider text-faint hover:text-fg"
                  >
                    {isCollapsed ? (
                      <ChevronRight className="h-3.5 w-3.5" />
                    ) : (
                      <ChevronDown className="h-3.5 w-3.5" />
                    )}
                    <span className="truncate">{groupName}</span>
                    <span className="ml-auto rounded bg-accent-soft px-1.5 text-[10px] font-semibold text-accent">
                      {items.length}
                    </span>
                  </button>

                  {!isCollapsed && (
                    <div className="mt-1 space-y-1">
                      {items.map((host) => (
                        <div
                          key={host.id}
                          onClick={() => onConnectHost(host)}
                          className="group cursor-pointer rounded-lg border border-transparent bg-bg p-2.5 transition hover:border-line-strong hover:bg-hover"
                        >
                          <div className="flex items-start justify-between gap-2">
                            <div className="min-w-0 flex-1">
                              <div className="flex items-center gap-1.5">
                                <span className="truncate text-xs font-semibold text-fg">
                                  {host.name}
                                </span>
                                {host.auth_type === 'key' && (
                                  <span title="SSH 私钥认证">
                                    <KeyRound className="h-3 w-3 shrink-0 text-warn" />
                                  </span>
                                )}
                              </div>
                              <div className="mt-0.5 truncate font-mono text-[11px] text-faint">
                                {host.username}@{host.hostname}:{host.port}
                              </div>
                            </div>

                            {/* Hover quick actions (mobile always visible) */}
                            <div
                              className="flex shrink-0 items-center gap-0.5 opacity-100 transition sm:opacity-0 sm:group-hover:opacity-100"
                              onClick={(e) => e.stopPropagation()}
                            >
                              <button
                                onClick={() => onOpenSftp(host)}
                                title="SFTP 文件浏览"
                                className="rounded p-1.5 text-dim hover:bg-accent-soft hover:text-accent sm:p-1"
                              >
                                <FolderOpen className="h-3.5 w-3.5" />
                              </button>
                              <button
                                onClick={() => onTestHost(host)}
                                title="TCP 连通性测试"
                                className="rounded p-1.5 text-dim hover:bg-ok/15 hover:text-ok sm:p-1"
                              >
                                <Activity className="h-3.5 w-3.5" />
                              </button>
                              <button
                                onClick={() => onEditHost(host)}
                                title="编辑主机"
                                className="rounded p-1.5 text-dim hover:bg-hover hover:text-fg sm:p-1"
                              >
                                <Pencil className="h-3.5 w-3.5" />
                              </button>
                              <button
                                onClick={() => onDeleteHost(host)}
                                title="删除主机"
                                className="rounded p-1.5 text-dim hover:bg-danger/15 hover:text-danger sm:p-1"
                              >
                                <Trash2 className="h-3.5 w-3.5" />
                              </button>
                            </div>
                          </div>

                          {host.tags.length > 0 && (
                            <div className="mt-1.5 flex flex-wrap gap-1">
                              {host.tags.map((t) => (
                                <span
                                  key={t}
                                  className="rounded bg-accent-soft px-1.5 py-0.5 text-[10px] text-accent"
                                >
                                  {t}
                                </span>
                              ))}
                            </div>
                          )}
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>

      {/* Footer user & settings bar */}
      <div className="flex items-center justify-between border-t border-line px-3 py-2.5">
        <div className="flex min-w-0 items-center gap-2">
          <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-accent-soft text-xs font-semibold text-accent">
            {username.slice(0, 1).toUpperCase()}
          </div>
          <span className="truncate text-xs font-medium text-dim">{username}</span>
        </div>
        <div className="flex items-center gap-1">
          <button
            onClick={onOpenSettings}
            title="系统与终端设置"
            className="rounded-lg p-2 text-dim transition hover:bg-hover hover:text-fg sm:p-1.5"
          >
            <Settings className="h-4 w-4" />
          </button>
          <button
            onClick={onLogout}
            title="退出登录"
            className="rounded-lg p-2 text-dim transition hover:bg-danger/15 hover:text-danger sm:p-1.5"
          >
            <LogOut className="h-4 w-4" />
          </button>
        </div>
      </div>
      </aside>
    </>
  );
}
