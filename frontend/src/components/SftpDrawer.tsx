import { useEffect, useRef, useState } from 'react';
import {
  AlertCircle,
  ArrowUp,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Download,
  File as FileIcon,
  Folder,
  FolderPlus,
  Loader2,
  Pencil,
  RefreshCw,
  RotateCw,
  SquarePen,
  Trash2,
  Upload,
  UploadCloud,
  X,
} from 'lucide-react';
import { ApiError, api } from '../api';
import type { HostItem, SftpEntry } from '../types';
import { ConfirmDialog } from './ConfirmDialog';
import { PromptDialog } from './PromptDialog';
import { useResizableDrawer } from './useResizableDrawer';

interface Props {
  host: HostItem;
  onClose: () => void;
  onNotify: (msg: string, tone?: 'success' | 'error') => void;
  onOpenEditor: (host: HostItem, entry: SftpEntry) => void;
}

type UploadStatus = 'queued' | 'uploading' | 'conflict' | 'done' | 'error' | 'canceled';

interface UploadTask {
  id: number;
  displayName: string;
  dirPath: string;
  file: File;
  remoteName: string;
  overwrite: boolean;
  loaded: number;
  total: number;
  speed: number;
  status: UploadStatus;
  error?: string;
}

type ConflictChoice = 'overwrite' | 'skip' | 'rename' | 'cancel';

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

function formatSpeed(bytesPerSec: number): string {
  if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return '—';
  return `${formatSize(bytesPerSec)}/s`;
}

function joinPath(base: string, rel: string): string {
  const b = base === '/' ? '' : base.replace(/\/+$/, '');
  const r = rel.replace(/^\/+/, '');
  return `${b}/${r}` || '/';
}

function statusLabel(task: UploadTask): string {
  switch (task.status) {
    case 'queued':
      return '等待';
    case 'uploading':
      return '上传中';
    case 'conflict':
      return '等待确认';
    case 'done':
      return '完成';
    case 'error':
      return '失败';
    case 'canceled':
      return task.error === '已跳过' ? '已跳过' : '已取消';
  }
}

export function SftpDrawer({ host, onClose, onNotify, onOpenEditor }: Props) {
  const [currentPath, setCurrentPath] = useState('.');
  const [pathInput, setPathInput] = useState('.');
  const [entries, setEntries] = useState<SftpEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [preparing, setPreparing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [dragOver, setDragOver] = useState(false);

  const [tasks, setTasks] = useState<UploadTask[]>([]);
  const [queueOpen, setQueueOpen] = useState(true);
  const [conflict, setConflict] = useState<{ taskId: number; name: string } | null>(null);
  const [mkdirOpen, setMkdirOpen] = useState(false);
  const [renameTarget, setRenameTarget] = useState<SftpEntry | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<SftpEntry | null>(null);
  const { style: drawerStyle, handleProps: drawerHandleProps } = useResizableDrawer(
    'wt-drawer-width-sftp',
    440,
  );

  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const dirInputRef = useRef<HTMLInputElement | null>(null);
  const tasksRef = useRef<UploadTask[]>([]);
  const activeIdsRef = useRef<Set<number>>(new Set());
  const controllersRef = useRef<Map<number, AbortController>>(new Map());
  const conflictResolverRef = useRef<{ taskId: number; resolve: (c: ConflictChoice) => void } | null>(
    null,
  );
  const taskCounterRef = useRef(1);
  const currentPathRef = useRef(currentPath);
  currentPathRef.current = currentPath;
  tasksRef.current = tasks;

  const loadDirRef = useRef<(targetPath?: string) => Promise<void>>(async () => {});

  const updateTasks = (updater: (prev: UploadTask[]) => UploadTask[]) => {
    setTasks((prev) => {
      const next = updater(prev);
      tasksRef.current = next;
      return next;
    });
  };

  const patchTask = (id: number, patch: Partial<UploadTask>) => {
    updateTasks((prev) => prev.map((t) => (t.id === id ? { ...t, ...patch } : t)));
  };

  const loadDir = async (targetPath?: string) => {
    setLoading(true);
    setError(null);
    try {
      const res = await api.sftpList(host.id, targetPath);
      setCurrentPath(res.current_path);
      setPathInput(res.current_path);
      setEntries(res.entries);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'SFTP 读取失败');
    } finally {
      setLoading(false);
    }
  };
  loadDirRef.current = loadDir;

  useEffect(() => {
    loadDir('.');
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [host.id]);

  useEffect(() => {
    if (dirInputRef.current) {
      dirInputRef.current.setAttribute('webkitdirectory', '');
      dirInputRef.current.setAttribute('directory', '');
    }
  }, []);

  // Abort all in-flight uploads when the drawer switches host / unmounts
  useEffect(() => {
    return () => {
      controllersRef.current.forEach((c) => c.abort());
      controllersRef.current.clear();
      const pending = conflictResolverRef.current;
      if (pending) {
        conflictResolverRef.current = null;
        pending.resolve('cancel');
      }
    };
  }, [host.id]);

  const goParent = () => {
    if (currentPath === '/' || !currentPath.includes('/')) {
      loadDir('/');
      return;
    }
    const parent = currentPath.replace(/\/[^/]+\/?$/, '') || '/';
    loadDir(parent);
  };

  const findFreeName = async (dirPath: string, name: string): Promise<string> => {
    try {
      const res = await api.sftpList(host.id, dirPath);
      const existing = new Set(res.entries.map((e) => e.name));
      const dot = name.lastIndexOf('.');
      const stem = dot > 0 ? name.slice(0, dot) : name;
      const ext = dot > 0 ? name.slice(dot) : '';
      for (let i = 1; i < 10000; i++) {
        const cand = `${stem} (${i})${ext}`;
        if (!existing.has(cand)) return cand;
      }
    } catch {
      // fall through to default
    }
    const dot = name.lastIndexOf('.');
    const stem = dot > 0 ? name.slice(0, dot) : name;
    const ext = dot > 0 ? name.slice(dot) : '';
    return `${stem} (1)${ext}`;
  };

  const askConflict = (taskId: number, name: string): Promise<ConflictChoice> => {
    return new Promise<ConflictChoice>((resolve) => {
      conflictResolverRef.current = { taskId, resolve };
      setConflict({ taskId, name });
    });
  };

  const resolveConflict = (choice: ConflictChoice) => {
    const pending = conflictResolverRef.current;
    conflictResolverRef.current = null;
    setConflict(null);
    pending?.resolve(choice);
  };

  const runUpload = async (taskId: number) => {
    if (activeIdsRef.current.has(taskId)) return;
    const initial = tasksRef.current.find((t) => t.id === taskId);
    if (!initial) return;
    activeIdsRef.current.add(taskId);

    const { dirPath, file } = initial;
    let remoteName = initial.remoteName;
    let overwrite = initial.overwrite;
    const controller = new AbortController();
    controllersRef.current.set(taskId, controller);
    let completed = false;

    const resetSampler = () => ({
      time: performance.now(),
      loaded: 0,
      speed: 0,
    });
    let sampler = resetSampler();

    try {
      for (;;) {
        patchTask(taskId, {
          status: 'uploading',
          loaded: 0,
          speed: 0,
          error: undefined,
          remoteName,
          overwrite,
        });
        try {
          await api.sftpUploadFile(host.id, dirPath, file, {
            name: remoteName,
            overwrite,
            signal: controller.signal,
            onProgress: (loaded, total) => {
              const now = performance.now();
              const dt = (now - sampler.time) / 1000;
              let speed = sampler.speed;
              if (dt >= 0.15) {
                const inst = Math.max(0, (loaded - sampler.loaded) / dt);
                speed = sampler.speed > 0 ? sampler.speed * 0.4 + inst * 0.6 : inst;
                sampler = { time: now, loaded, speed };
              }
              patchTask(taskId, { loaded, total: total || file.size, speed });
            },
          });
          completed = true;
          patchTask(taskId, {
            status: 'done',
            loaded: file.size,
            total: file.size,
            speed: 0,
            remoteName,
          });
          break;
        } catch (err) {
          if (err instanceof ApiError && err.status === 409 && err.code === 'exists') {
            patchTask(taskId, { status: 'conflict', speed: 0 });
            const choice = await askConflict(taskId, remoteName);
            if (controller.signal.aborted || choice === 'cancel') {
              patchTask(taskId, { status: 'canceled', speed: 0 });
              break;
            }
            if (choice === 'overwrite') {
              overwrite = true;
              sampler = resetSampler();
              continue;
            }
            if (choice === 'rename') {
              remoteName = await findFreeName(dirPath, remoteName);
              overwrite = false;
              sampler = resetSampler();
              continue;
            }
            // skip
            patchTask(taskId, { status: 'canceled', speed: 0, error: '已跳过' });
            break;
          }
          if (err instanceof ApiError && err.code === 'aborted') {
            patchTask(taskId, { status: 'canceled', speed: 0 });
            break;
          }
          patchTask(taskId, {
            status: 'error',
            speed: 0,
            error: err instanceof Error ? err.message : '上传失败',
          });
          break;
        }
      }
    } finally {
      activeIdsRef.current.delete(taskId);
      controllersRef.current.delete(taskId);
      if (completed) {
        const cur = currentPathRef.current;
        void loadDirRef.current(cur);
      }
      window.setTimeout(() => pumpQueueRef.current(), 0);
    }
  };

  const pumpQueueRef = useRef<() => void>(() => {});
  pumpQueueRef.current = () => {
    const active = tasksRef.current.filter(
      (t) => t.status === 'uploading' || t.status === 'conflict',
    ).length;
    let slots = 2 - active;
    if (slots <= 0) return;
    for (const t of tasksRef.current) {
      if (t.status !== 'queued') continue;
      if (slots <= 0) break;
      if (activeIdsRef.current.has(t.id)) continue;
      slots--;
      void runUpload(t.id);
    }
  };

  useEffect(() => {
    pumpQueueRef.current();
  }, [tasks]);

  const enqueue = (
    items: { file: File; dirPath: string; displayName: string }[],
  ) => {
    if (items.length === 0) return;
    setQueueOpen(true);
    const next: UploadTask[] = items.map((item) => ({
      id: taskCounterRef.current++,
      displayName: item.displayName,
      dirPath: item.dirPath,
      file: item.file,
      remoteName: item.file.name,
      overwrite: false,
      loaded: 0,
      total: item.file.size,
      speed: 0,
      status: 'queued',
    }));
    updateTasks((prev) => [...prev, ...next]);
  };

  const enqueuePlainFiles = (fileList: FileList | File[] | null) => {
    if (!fileList) return;
    const files = Array.from(fileList);
    if (files.length === 0) return;
    const dir = currentPathRef.current;
    enqueue(files.map((f) => ({ file: f, dirPath: dir, displayName: f.name })));
  };

  const handleUploadFolder = async (fileList: FileList | null) => {
    if (!fileList || fileList.length === 0) return;
    setPreparing(true);
    try {
      const base = currentPathRef.current;
      const files = Array.from(fileList);
      const dirSet = new Set<string>();
      for (const f of files) {
        const rel = (f as File & { webkitRelativePath?: string }).webkitRelativePath || f.name;
        const parts = rel.split('/').filter(Boolean);
        parts.pop();
        for (let i = 1; i <= parts.length; i++) {
          dirSet.add(parts.slice(0, i).join('/'));
        }
      }
      const dirs = Array.from(dirSet).sort((a, b) => a.split('/').length - b.split('/').length);
      for (const relDir of dirs) {
        const target = joinPath(base, relDir);
        try {
          await api.sftpMkdir(host.id, target);
        } catch {
          // directory may already exist; upload attempts below will surface real errors
        }
      }
      enqueue(
        files.map((f) => {
          const rel = (f as File & { webkitRelativePath?: string }).webkitRelativePath || f.name;
          const parts = rel.split('/').filter(Boolean);
          parts.pop();
          return {
            file: f,
            dirPath: parts.length > 0 ? joinPath(base, parts.join('/')) : base,
            displayName: rel,
          };
        }),
      );
      void loadDirRef.current(base);
    } finally {
      setPreparing(false);
    }
  };

  const cancelTask = (id: number) => {
    const pending = conflictResolverRef.current;
    if (pending && pending.taskId === id) {
      resolveConflict('cancel');
      return;
    }
    const ctrl = controllersRef.current.get(id);
    if (ctrl) ctrl.abort();
    const task = tasksRef.current.find((t) => t.id === id);
    if (task && task.status === 'queued') {
      patchTask(id, { status: 'canceled', speed: 0 });
    }
  };

  const retryTask = (id: number) => {
    const task = tasksRef.current.find((t) => t.id === id);
    if (!task) return;
    if (task.status !== 'error' && task.status !== 'canceled') return;
    patchTask(id, { status: 'queued', loaded: 0, speed: 0, error: undefined, overwrite: false });
  };

  const clearFinished = () => {
    updateTasks((prev) => prev.filter((t) => t.status !== 'done' && t.status !== 'canceled'));
  };

  const removeTask = (id: number) => {
    cancelTask(id);
    updateTasks((prev) => prev.filter((t) => t.id !== id));
  };

  const createFolder = async (folderName: string) => {
    const target = joinPath(currentPath, folderName);
    try {
      await api.sftpMkdir(host.id, target);
      onNotify(`已创建目录 ${folderName}`, 'success');
      await loadDir(currentPath);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : '创建目录失败', 'error');
    }
  };

  const handleMkdir = () => {
    setMkdirOpen(true);
  };

  const renameEntry = async (entry: SftpEntry, nextName: string) => {
    if (!nextName || nextName.trim() === entry.name) return;
    const base = currentPath === '/' ? '' : currentPath.replace(/\/$/, '');
    const newPath = `${base}/${nextName.trim()}`;
    try {
      await api.sftpRename(host.id, entry.path, newPath);
      onNotify('重命名成功', 'success');
      await loadDir(currentPath);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : '重命名失败', 'error');
    }
  };

  const handleRename = (entry: SftpEntry) => {
    setRenameTarget(entry);
  };

  const deleteEntry = async (entry: SftpEntry) => {
    try {
      await api.sftpDelete(host.id, entry.path, entry.is_dir);
      onNotify(`已删除 ${entry.name}`, 'success');
      await loadDir(currentPath);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : '删除失败', 'error');
    }
  };

  const handleDelete = (entry: SftpEntry) => {
    setDeleteTarget(entry);
  };

  const activeCount = tasks.filter((t) => t.status === 'uploading' || t.status === 'conflict').length;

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
      {/* Header */}
      <div className="flex items-center justify-between gap-2 border-b border-line px-3.5 py-2.5">
        <div className="min-w-0">
          <div className="flex min-w-0 items-center gap-1.5 text-xs font-semibold text-fg">
            <Folder className="h-4 w-4 shrink-0 text-accent" />
            <span className="min-w-0 truncate">SFTP · {host.name}</span>
          </div>
          <div className="truncate font-mono text-[11px] text-faint">
            {host.username}@{host.hostname}:{host.port}
          </div>
        </div>
        <button
          onClick={onClose}
          title="关闭 SFTP 面板"
          className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg p-2 text-dim transition hover:bg-hover hover:text-fg sm:h-auto sm:w-auto sm:p-1"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      {/* Path toolbar */}
      <div className="space-y-2 border-b border-line p-2.5">
        <form
          onSubmit={(e) => {
            e.preventDefault();
            loadDir(pathInput);
          }}
          className="flex items-center gap-1.5"
        >
          <button
            type="button"
            onClick={goParent}
            title="上级目录"
            className="rounded-md border border-line bg-elev2 p-1.5 text-dim transition hover:border-accent-ring hover:text-fg"
          >
            <ArrowUp className="h-3.5 w-3.5" />
          </button>
          <input
            type="text"
            value={pathInput}
            onChange={(e) => setPathInput(e.target.value)}
            className="min-w-0 flex-1 rounded-md border border-line bg-bg px-2.5 py-1 font-mono text-xs text-fg outline-none transition focus:border-accent"
          />
          <button
            type="button"
            onClick={() => loadDir(currentPath)}
            title="刷新"
            className="rounded-md border border-line bg-elev2 p-1.5 text-dim transition hover:border-accent-ring hover:text-fg"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} />
          </button>
        </form>

        <div className="flex flex-wrap items-center gap-1.5">
          <input
            ref={fileInputRef}
            type="file"
            multiple
            className="hidden"
            onChange={(e) => {
              enqueuePlainFiles(e.target.files);
              e.target.value = '';
            }}
          />
          <input
            ref={dirInputRef}
            type="file"
            multiple
            className="hidden"
            onChange={(e) => {
              void handleUploadFolder(e.target.files);
              e.target.value = '';
            }}
          />
          <button
            onClick={() => fileInputRef.current?.click()}
            disabled={preparing}
            className="flex flex-1 items-center justify-center gap-1.5 rounded-md bg-accent-soft px-2.5 py-1.5 text-xs font-medium text-accent transition hover:bg-hover disabled:opacity-50"
          >
            <Upload className="h-3.5 w-3.5" />
            上传文件
          </button>
          <button
            onClick={() => dirInputRef.current?.click()}
            disabled={preparing}
            className="flex flex-1 items-center justify-center gap-1.5 rounded-md border border-line bg-elev2 px-2.5 py-1.5 text-xs text-dim transition hover:border-accent-ring hover:text-fg disabled:opacity-50"
          >
            <UploadCloud className="h-3.5 w-3.5" />
            {preparing ? '创建目录...' : '上传文件夹'}
          </button>
          <button
            onClick={handleMkdir}
            className="flex items-center justify-center gap-1.5 rounded-md border border-line bg-elev2 px-2.5 py-1.5 text-xs text-dim transition hover:border-accent-ring hover:text-fg"
          >
            <FolderPlus className="h-3.5 w-3.5" />
            新建目录
          </button>
        </div>
      </div>

      {/* Upload queue */}
      {tasks.length > 0 && (
        <div className="border-b border-line bg-elev2/60">
          <div className="flex items-center justify-between px-2.5 py-1.5">
            <button
              onClick={() => setQueueOpen((v) => !v)}
              className="flex items-center gap-1.5 text-[11px] font-semibold text-fg"
            >
              {queueOpen ? (
                <ChevronDown className="h-3.5 w-3.5" />
              ) : (
                <ChevronRight className="h-3.5 w-3.5" />
              )}
              <span>上传队列</span>
              <span className="rounded bg-accent-soft px-1.5 py-0.5 text-[10px] font-medium text-accent">
                {tasks.length}
              </span>
              {activeCount > 0 && (
                <span className="flex items-center gap-1 text-[10px] font-normal text-accent">
                  <Loader2 className="h-3 w-3 animate-spin" />
                  {activeCount} 个进行中
                </span>
              )}
            </button>
            <button
              onClick={clearFinished}
              className="rounded px-1.5 py-0.5 text-[11px] text-dim transition hover:bg-hover hover:text-fg"
            >
              清除已完成
            </button>
          </div>
          {queueOpen && (
            <div className="max-h-[210px] space-y-1 overflow-y-auto px-2 pb-2">
              {tasks.map((task) => {
                const pct =
                  task.status === 'done'
                    ? 100
                    : task.total > 0
                      ? Math.min(100, Math.round((task.loaded / task.total) * 100))
                      : 0;
                const statusColor =
                  task.status === 'done'
                    ? 'text-ok'
                    : task.status === 'error'
                      ? 'text-danger'
                      : task.status === 'uploading' || task.status === 'conflict'
                        ? 'text-accent'
                        : 'text-faint';
                const barColor =
                  task.status === 'done'
                    ? 'bg-ok'
                    : task.status === 'error'
                      ? 'bg-danger'
                      : task.status === 'canceled'
                        ? 'bg-faint'
                        : 'bg-accent';
                const canCancel =
                  task.status === 'queued' ||
                  task.status === 'uploading' ||
                  task.status === 'conflict';
                const canRetry = task.status === 'error' || task.status === 'canceled';
                return (
                  <div
                    key={task.id}
                    className="rounded-lg border border-line bg-elev p-2 text-[11px]"
                  >
                    <div className="flex items-center gap-1.5">
                      {task.status === 'done' ? (
                        <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-ok" />
                      ) : task.status === 'error' ? (
                        <AlertCircle className="h-3.5 w-3.5 shrink-0 text-danger" />
                      ) : task.status === 'uploading' || task.status === 'conflict' ? (
                        <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-accent" />
                      ) : (
                        <FileIcon className="h-3.5 w-3.5 shrink-0 text-faint" />
                      )}
                      <span className="min-w-0 flex-1 truncate font-medium text-fg" title={task.displayName}>
                        {task.displayName}
                      </span>
                      <span className={`shrink-0 ${statusColor}`}>{statusLabel(task)}</span>
                      {canCancel && (
                        <button
                          onClick={() => cancelTask(task.id)}
                          title={task.status === 'conflict' ? '取消' : '取消上传'}
                          className="shrink-0 rounded p-0.5 text-dim hover:bg-danger/15 hover:text-danger"
                        >
                          <X className="h-3 w-3" />
                        </button>
                      )}
                      {canRetry && (
                        <button
                          onClick={() => retryTask(task.id)}
                          title="重试"
                          className="shrink-0 rounded p-0.5 text-dim hover:bg-accent-soft hover:text-accent"
                        >
                          <RotateCw className="h-3 w-3" />
                        </button>
                      )}
                      {!canCancel && (
                        <button
                          onClick={() => removeTask(task.id)}
                          title="移除记录"
                          className="shrink-0 rounded p-0.5 text-faint hover:text-fg"
                        >
                          <X className="h-3 w-3" />
                        </button>
                      )}
                    </div>
                    <div className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full bg-elev2">
                      <div
                        className={`h-full rounded-full transition-[width] duration-150 ${barColor}`}
                        style={{ width: `${pct}%` }}
                      />
                    </div>
                    <div className="mt-1 flex flex-wrap items-center justify-between gap-x-2 gap-y-0.5 font-mono text-[10px] text-faint">
                      <span className="break-all">
                        {formatSize(task.loaded)} / {formatSize(task.total)}
                      </span>
                      <span className="break-all">
                        {task.status === 'uploading' ? formatSpeed(task.speed) : task.error ? task.error : ''}
                      </span>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}

      {/* File listing */}
      <div
        className={`relative flex-1 overflow-y-auto p-2 transition ${
          dragOver ? 'bg-accent-soft ring-2 ring-inset ring-accent-ring' : ''
        }`}
        onDragOver={(e) => {
          e.preventDefault();
          if (e.dataTransfer.types.includes('Files')) setDragOver(true);
        }}
        onDragLeave={(e) => {
          if (e.currentTarget === e.target) setDragOver(false);
        }}
        onDrop={(e) => {
          e.preventDefault();
          setDragOver(false);
          if (e.dataTransfer.files.length > 0) enqueuePlainFiles(e.dataTransfer.files);
        }}
      >
        {dragOver && (
          <div className="pointer-events-none absolute inset-2 z-10 flex items-center justify-center rounded-xl border-2 border-dashed border-accent-ring bg-elev/80 text-xs font-medium text-accent">
            松开即可上传到 {currentPath}
          </div>
        )}

        {error && (
          <div className="m-2 rounded-lg border border-danger/30 bg-danger/10 p-3 text-xs text-danger">
            {error}
          </div>
        )}

        {!error && loading && entries.length === 0 ? (
          <div className="py-12 text-center text-xs text-faint">正在加载目录…</div>
        ) : entries.length === 0 && !error ? (
          <div className="py-12 text-center text-xs text-faint">
            <UploadCloud className="mx-auto mb-2 h-7 w-7 opacity-60" />
            这个目录是空的，拖文件到这里上传
          </div>
        ) : (
          <div className="space-y-0.5">
            {entries.map((entry) => (
              <div
                key={entry.path}
                onDoubleClick={() => {
                  if (entry.is_dir) loadDir(entry.path);
                  else onOpenEditor(host, entry);
                }}
                className="group flex items-center gap-2 rounded-lg px-2 py-1.5 text-xs transition hover:bg-hover"
              >
                {entry.is_dir ? (
                  <button
                    onClick={() => loadDir(entry.path)}
                    className="flex min-w-0 flex-1 items-center gap-2 text-left"
                  >
                    <Folder className="h-4 w-4 shrink-0 text-warn" />
                    <span className="truncate font-medium text-fg">{entry.name}</span>
                  </button>
                ) : (
                  <div
                    className="flex min-w-0 flex-1 cursor-pointer items-center gap-2"
                    title="双击在线编辑"
                  >
                    <FileIcon className="h-4 w-4 shrink-0 text-dim" />
                    <span className="truncate text-fg">{entry.name}</span>
                  </div>
                )}

                {entry.is_dir ? (
                  <span className="hidden shrink-0 font-mono text-[10px] text-faint sm:inline">
                    {entry.permissions}
                  </span>
                ) : (
                  <span className="shrink-0 font-mono text-[10px] text-faint">
                    {formatSize(entry.size)}
                  </span>
                )}

                <div className="flex shrink-0 items-center gap-0.5 opacity-100 transition sm:opacity-0 sm:group-hover:opacity-100">
                  {!entry.is_dir && (
                    <>
                      <button
                        onClick={() => onOpenEditor(host, entry)}
                        title="在线编辑"
                        className="rounded p-1.5 text-dim hover:bg-accent-soft hover:text-accent sm:p-1"
                      >
                        <SquarePen className="h-3.5 w-3.5" />
                      </button>
                      <a
                        href={api.sftpDownloadUrl(host.id, entry.path)}
                        title="下载文件"
                        className="rounded p-1.5 text-dim hover:bg-accent-soft hover:text-accent sm:p-1"
                      >
                        <Download className="h-3.5 w-3.5" />
                      </a>
                    </>
                  )}
                  <button
                    onClick={() => handleRename(entry)}
                    title="重命名"
                    className="rounded p-1.5 text-dim hover:bg-hover hover:text-fg sm:p-1"
                  >
                    <Pencil className="h-3.5 w-3.5" />
                  </button>
                  <button
                    onClick={() => handleDelete(entry)}
                    title="删除"
                    className="rounded p-1.5 text-dim hover:bg-danger/15 hover:text-danger sm:p-1"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Upload conflict dialog */}
      {conflict && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-4 backdrop-blur-sm">
          <div className="max-h-[92dvh] w-full max-w-sm overflow-y-auto rounded-2xl border border-line-strong bg-elev p-4 shadow-2xl sm:p-5">
            <div className="flex items-start gap-2.5">
              <AlertCircle className="mt-0.5 h-5 w-5 shrink-0 text-warn" />
              <div className="min-w-0">
                <h3 className="text-sm font-semibold text-fg">远端已存在同名文件</h3>
                <p className="mt-1 break-all font-mono text-xs text-dim">{conflict.name}</p>
              </div>
            </div>
            <div className="mt-4 flex flex-col gap-2 text-xs">
              <button
                onClick={() => resolveConflict('overwrite')}
                className="rounded-lg bg-accent px-3 py-2 font-medium text-white transition hover:bg-accent-hover"
              >
                覆盖已有文件
              </button>
              <button
                onClick={() => resolveConflict('rename')}
                className="rounded-lg border border-line bg-elev2 px-3 py-2 text-fg transition hover:border-accent-ring"
              >
                重命名后上传（自动编号）
              </button>
              <button
                onClick={() => resolveConflict('skip')}
                className="rounded-lg border border-line px-3 py-2 text-dim transition hover:bg-hover hover:text-fg"
              >
                跳过此文件
              </button>
              <button
                onClick={() => resolveConflict('cancel')}
                className="rounded-lg px-3 py-1.5 text-[11px] text-faint transition hover:text-fg"
              >
                取消上传
              </button>
            </div>
          </div>
        </div>
      )}
      </div>

      {mkdirOpen && (
        <PromptDialog
          title="新建目录"
          label="输入要创建的新文件夹名称："
          confirmLabel="创建"
          cancelLabel="取消"
          onConfirm={(value) => {
            setMkdirOpen(false);
            void createFolder(value);
          }}
          onCancel={() => setMkdirOpen(false)}
        />
      )}

      {renameTarget && (
        <PromptDialog
          title="重命名"
          label="输入新名称："
          initialValue={renameTarget.name}
          confirmLabel="重命名"
          cancelLabel="取消"
          onConfirm={(value) => {
            const target = renameTarget;
            setRenameTarget(null);
            void renameEntry(target, value);
          }}
          onCancel={() => setRenameTarget(null)}
        />
      )}

      {deleteTarget && (
        <ConfirmDialog
          title="删除确认"
          message={`确定删除远端${deleteTarget.is_dir ? '空目录' : '文件'} “${deleteTarget.name}” 吗？`}
          confirmLabel="删除"
          cancelLabel="取消"
          tone="danger"
          onConfirm={() => {
            const target = deleteTarget;
            setDeleteTarget(null);
            void deleteEntry(target);
          }}
          onCancel={() => setDeleteTarget(null)}
        />
      )}
    </>
  );
}
