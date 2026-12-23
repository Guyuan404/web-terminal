import { useMemo, useState, type FormEvent } from 'react';
import { Code2, Copy, Pencil, Play, Plus, Search, Trash2, X } from 'lucide-react';
import { api } from '../api';
import type { SnippetItem } from '../types';
import { ConfirmDialog } from './ConfirmDialog';
import { useResizableDrawer } from './useResizableDrawer';

interface Props {
  snippets: SnippetItem[];
  hasActiveTerminal: boolean;
  onRunSnippet: (command: string, execute: boolean) => void;
  onChanged: () => void;
  onClose: () => void;
  onNotify: (msg: string, tone?: 'success' | 'error') => void;
}

const inputCls =
  'w-full rounded-lg border border-line bg-bg px-2.5 py-2 text-fg placeholder-faint outline-none transition focus:border-accent';

export function SnippetsDrawer({
  snippets,
  hasActiveTerminal,
  onRunSnippet,
  onChanged,
  onClose,
  onNotify,
}: Props) {
  const [query, setQuery] = useState('');
  const [editing, setEditing] = useState<SnippetItem | null>(null);
  const [creating, setCreating] = useState(false);

  const [name, setName] = useState('');
  const [category, setCategory] = useState('通用');
  const [command, setCommand] = useState('');
  const [description, setDescription] = useState('');
  const [saving, setSaving] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<SnippetItem | null>(null);
  const { style: drawerStyle, handleProps: drawerHandleProps } = useResizableDrawer(
    'wt-drawer-width-snippets',
    384,
  );

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return snippets;
    return snippets.filter(
      (s) =>
        s.name.toLowerCase().includes(q) ||
        s.command.toLowerCase().includes(q) ||
        s.category.toLowerCase().includes(q) ||
        s.description.toLowerCase().includes(q),
    );
  }, [snippets, query]);

  const startCreate = () => {
    setEditing(null);
    setName('');
    setCategory('通用');
    setCommand('');
    setDescription('');
    setCreating(true);
  };

  const startEdit = (s: SnippetItem) => {
    setCreating(false);
    setEditing(s);
    setName(s.name);
    setCategory(s.category);
    setCommand(s.command);
    setDescription(s.description);
  };

  const handleSave = async (e: FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      const payload = { name, category, command, description };
      if (editing) {
        await api.updateSnippet(editing.id, payload);
        onNotify('命令片段已更新', 'success');
      } else {
        await api.createSnippet(payload);
        onNotify('命令片段已添加', 'success');
      }
      setEditing(null);
      setCreating(false);
      onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : '保存失败', 'error');
    } finally {
      setSaving(false);
    }
  };

  const deleteSnippet = async (s: SnippetItem) => {
    try {
      await api.deleteSnippet(s.id);
      onNotify('已删除命令片段', 'success');
      onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : '删除失败', 'error');
    }
  };

  const handleDelete = (s: SnippetItem) => {
    setDeleteTarget(s);
  };

  const showForm = creating || editing !== null;

  return (
    <>
      <div className="fixed inset-0 z-30 bg-scrim sm:hidden" onClick={onClose} />
      <div style={drawerStyle} className="fixed inset-y-0 right-0 z-40 flex h-full w-full flex-col border-l border-line bg-elev pt-[env(safe-area-inset-top)] pb-[env(safe-area-inset-bottom)] sm:relative sm:z-auto sm:w-[var(--drawer-w)] sm:shrink-0 sm:pt-0 sm:pb-0">
      <div
        role="separator"
        aria-orientation="vertical"
        title="拖动调整宽度"
        {...drawerHandleProps}
        className="group absolute inset-y-0 left-0 z-20 hidden w-1.5 -translate-x-1/2 cursor-col-resize touch-none sm:block"
      >
        <div className="h-full w-full transition group-hover:bg-accent-ring" />
      </div>
      <div className="flex items-center justify-between gap-2 border-b border-line px-3.5 py-2.5">
        <div className="flex min-w-0 items-center gap-2 text-xs font-semibold text-fg">
          <Code2 className="h-4 w-4 shrink-0 text-accent" />
          <span className="truncate">命令片段</span>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          <button
            onClick={startCreate}
            title="新建命令片段"
            className="flex h-8 items-center gap-1 rounded-md bg-accent-soft px-2.5 text-xs font-medium text-accent transition hover:bg-hover sm:h-auto sm:px-2 sm:py-1"
          >
            <Plus className="h-3.5 w-3.5" /> 新建
          </button>
          <button
            onClick={onClose}
            title="关闭片段面板"
            className="flex h-10 w-10 items-center justify-center rounded-lg p-2 text-dim transition hover:bg-hover hover:text-fg sm:h-auto sm:w-auto sm:p-1"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      {showForm ? (
        <form onSubmit={handleSave} className="flex-1 space-y-3 overflow-y-auto p-3.5 text-xs">
          <div className="text-sm font-medium text-fg">
            {editing ? '编辑命令片段' : '新建命令片段'}
          </div>
          <div>
            <label className="mb-1 block text-dim">名称</label>
            <input
              type="text"
              required
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="例如：查看 Nginx 日志"
              className={inputCls}
            />
          </div>
          <div>
            <label className="mb-1 block text-dim">分类</label>
            <input
              type="text"
              value={category}
              onChange={(e) => setCategory(e.target.value)}
              placeholder="系统监控 / 容器运维 / 网络排查"
              className={inputCls}
            />
          </div>
          <div>
            <label className="mb-1 block text-dim">Shell 命令</label>
            <textarea
              required
              rows={4}
              value={command}
              onChange={(e) => setCommand(e.target.value)}
              placeholder="tail -n 100 -f /var/log/nginx/error.log"
              className={`${inputCls} font-mono text-[11px]`}
            />
          </div>
          <div>
            <label className="mb-1 block text-dim">说明（可选）</label>
            <input
              type="text"
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              placeholder="用途简述"
              className={inputCls}
            />
          </div>
          <div className="flex gap-2 pt-2">
            <button
              type="submit"
              disabled={saving}
              className="flex-1 rounded-lg bg-accent py-2 font-medium text-white transition hover:bg-accent-hover disabled:opacity-50"
            >
              {saving ? '保存中...' : '保存'}
            </button>
            <button
              type="button"
              onClick={() => {
                setCreating(false);
                setEditing(null);
              }}
              className="rounded-lg border border-line px-4 py-2 text-dim transition hover:bg-hover hover:text-fg"
            >
              取消
            </button>
          </div>
        </form>
      ) : (
        <>
          <div className="border-b border-line p-2.5">
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-faint" />
              <input
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="搜索命令片段..."
                className="w-full rounded-lg border border-line bg-bg py-1.5 pl-8 pr-3 text-xs text-fg placeholder-faint outline-none transition focus:border-accent"
              />
            </div>
          </div>

          <div className="flex-1 space-y-2 overflow-y-auto p-2.5">
            {filtered.map((s) => (
              <div
                key={s.id}
                className="rounded-lg border border-line bg-elev2 p-2.5 transition hover:border-accent-ring"
              >
                <div className="flex items-start justify-between gap-2">
                  <div>
                    <div className="flex items-center gap-1.5">
                      <span className="text-xs font-medium text-fg">{s.name}</span>
                      <span className="rounded bg-accent-soft px-1.5 py-0.5 text-[10px] text-accent">
                        {s.category}
                      </span>
                    </div>
                    {s.description && <p className="mt-0.5 text-[11px] text-dim">{s.description}</p>}
                  </div>
                  <div className="flex shrink-0 items-center gap-0.5">
                    <button
                      onClick={() => startEdit(s)}
                      title="编辑"
                      className="rounded p-1.5 text-dim hover:bg-hover hover:text-fg sm:p-1"
                    >
                      <Pencil className="h-3.5 w-3.5" />
                    </button>
                    <button
                      onClick={() => handleDelete(s)}
                      title="删除"
                      className="rounded p-1.5 text-dim hover:bg-danger/15 hover:text-danger sm:p-1"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>

                <pre className="mt-2 overflow-x-auto rounded-md border border-line bg-bg p-2 font-mono text-[11px] text-dim">
                  {s.command}
                </pre>

                <div className="mt-2 flex flex-wrap items-center gap-1.5">
                  <button
                    disabled={!hasActiveTerminal}
                    onClick={() => onRunSnippet(s.command, true)}
                    className="flex min-h-8 flex-1 items-center justify-center gap-1 rounded-md bg-accent-soft px-2 py-1 text-[11px] font-medium text-accent transition hover:bg-hover disabled:cursor-not-allowed disabled:opacity-40 sm:min-h-0"
                  >
                    <Play className="h-3 w-3" />
                    立即执行
                  </button>
                  <button
                    disabled={!hasActiveTerminal}
                    onClick={() => onRunSnippet(s.command, false)}
                    className="flex min-h-8 items-center justify-center gap-1 rounded-md border border-line bg-elev px-2.5 py-1 text-[11px] text-dim transition hover:bg-hover hover:text-fg disabled:cursor-not-allowed disabled:opacity-40 sm:min-h-0"
                  >
                    仅粘贴
                  </button>
                  <button
                    onClick={() => {
                      navigator.clipboard.writeText(s.command);
                      onNotify('命令已复制', 'success');
                    }}
                    title="复制命令"
                    className="flex h-8 w-8 items-center justify-center rounded-md border border-line bg-elev p-1 text-dim transition hover:bg-hover hover:text-fg sm:h-auto sm:w-auto"
                  >
                    <Copy className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            ))}
          </div>
        </>
      )}
      </div>

      {deleteTarget && (
        <ConfirmDialog
          title="删除命令片段"
          message={`确定删除命令片段 "${deleteTarget.name}" 吗？`}
          confirmLabel="删除"
          cancelLabel="取消"
          tone="danger"
          onConfirm={() => {
            const target = deleteTarget;
            setDeleteTarget(null);
            void deleteSnippet(target);
          }}
          onCancel={() => setDeleteTarget(null)}
        />
      )}
    </>
  );
}
