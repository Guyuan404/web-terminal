import { useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  ArrowDown,
  ArrowUp,
  Gauge,
  ListTree,
  RefreshCw,
  Search,
  X,
  XCircle,
} from 'lucide-react';
import type {
  HostItem,
  MonitorCpu,
  MonitorDisk,
  MonitorMemory,
  MonitorNet,
  MonitorProcess,
  MonitorSnapshot,
} from '../types';
import { useResizableDrawer } from './useResizableDrawer';

interface Props {
  host: HostItem;
  onClose: () => void;
  onNotify: (msg: string, tone?: 'success' | 'error') => void;
}

type ConnStatus = 'connecting' | 'connected' | 'disconnected';
type SortKey = 'cpu' | 'mem' | 'pid' | 'name';
type SortDir = 'asc' | 'desc';

const HISTORY_LEN = 60;
const BACKOFF = [1000, 2000, 5000, 10000];

function formatBytes(bytes: number, digits = 1): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  if (bytes < 1024 ** 2) return `${(bytes / 1024).toFixed(digits)} KB`;
  if (bytes < 1024 ** 3) return `${(bytes / 1024 ** 2).toFixed(digits)} MB`;
  if (bytes < 1024 ** 4) return `${(bytes / 1024 ** 3).toFixed(digits)} GB`;
  return `${(bytes / 1024 ** 4).toFixed(2)} TB`;
}

function formatRate(bytesPerSec: number): string {
  return `${formatBytes(bytesPerSec, 1)}/s`;
}

function formatUptime(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const days = Math.floor(s / 86400);
  const hours = Math.floor((s % 86400) / 3600);
  const mins = Math.floor((s % 3600) / 60);
  const parts: string[] = [];
  if (days > 0) parts.push(`${days}天`);
  if (hours > 0 || days > 0) parts.push(`${hours}小时`);
  parts.push(`${mins}分`);
  return parts.join(' ');
}

function pct(part: number, total: number): number {
  if (!total || total <= 0) return 0;
  return Math.min(100, Math.max(0, (part / total) * 100));
}

function primaryDisk(disks: MonitorDisk[] | undefined): MonitorDisk | null {
  if (!disks || disks.length === 0) return null;
  return disks.find((d) => d.mount === '/') ?? disks[0];
}

function processName(command: string): string {
  const first = command.trim().split(/\s+/)[0] ?? '';
  const cleaned = first.replace(/^\[/, '').replace(/\]$/, '');
  const base = cleaned.split('/').pop() ?? cleaned;
  return base || command;
}

function Sparkline({
  data,
  max,
  height = 46,
}: {
  data: number[];
  max?: number;
  height?: number;
}) {
  const W = 200;
  const H = 40;
  const top = Math.max(max ?? 0, ...data, 1e-9);
  const xAt = (i: number) => {
    if (data.length <= 1) return W;
    return ((HISTORY_LEN - data.length + i) / (HISTORY_LEN - 1)) * W;
  };
  const yAt = (v: number) => H - Math.min(1, Math.max(0, v / top)) * (H - 2) - 1;
  const pts = data.map((v, i) => `${xAt(i).toFixed(2)},${yAt(v).toFixed(2)}`);
  const line = pts.length > 0 ? `M ${pts.join(' L ')}` : '';
  const area =
    data.length > 0
      ? `${line} L ${xAt(data.length - 1).toFixed(2)},${H} L ${xAt(0).toFixed(2)},${H} Z`
      : '';

  return (
    <div className="relative w-full" style={{ height }}>
      <svg
        viewBox={`0 0 ${W} ${H}`}
        preserveAspectRatio="none"
        className="h-full w-full overflow-visible"
      >
        {[0.25, 0.5, 0.75].map((g) => (
          <line
            key={g}
            x1={0}
            x2={W}
            y1={H * g}
            y2={H * g}
            stroke="var(--border)"
            strokeWidth={0.5}
            vectorEffect="non-scaling-stroke"
          />
        ))}
        {area && <path d={area} fill="var(--accent-soft)" stroke="none" />}
        {line && (
          <path
            d={line}
            fill="none"
            stroke="var(--accent)"
            strokeWidth={1.6}
            strokeLinejoin="round"
            strokeLinecap="round"
            vectorEffect="non-scaling-stroke"
          />
        )}
      </svg>
    </div>
  );
}

function MiniBar({ value }: { value: number }) {
  const v = Math.min(100, Math.max(0, value));
  return (
    <div
      className="relative h-12 w-1.5 overflow-hidden rounded-sm bg-elev2"
      title={`${v.toFixed(1)}%`}
    >
      <div
        className="absolute bottom-0 left-0 w-full rounded-sm bg-accent transition-[height] duration-500"
        style={{ height: `${Math.max(3, v)}%`, opacity: 0.45 + (v / 100) * 0.55 }}
      />
    </div>
  );
}

function CpuCard({
  cpu,
  history,
}: {
  cpu: MonitorCpu | undefined;
  history: number[];
}) {
  const usage = cpu?.usage ?? 0;
  const cores = cpu?.cores ?? [];
  const load = cpu?.load ?? [];
  return (
    <div className="rounded-xl border border-line bg-elev2/60 p-3">
      <div className="flex items-start justify-between gap-3">
        <div className="flex items-center gap-1.5 text-xs font-semibold text-fg">
          <span>CPU</span>
        </div>
        <div className="text-right">
          <div className="font-mono text-2xl font-semibold leading-none text-fg">
            {usage.toFixed(1)}%
          </div>
          <div className="mt-1 font-mono text-[10px] text-faint">{cores.length} 核心</div>
        </div>
      </div>
      <div className="mt-2">
        <Sparkline data={history} max={100} />
      </div>
      <div className="mt-2 flex items-end gap-3">
        <div className="flex flex-wrap gap-0.5">
          {cores.slice(0, 64).map((c, i) => (
            <MiniBar key={i} value={c} />
          ))}
          {cores.length === 0 && (
            <div className="text-[10px] text-faint">暂无核心数据</div>
          )}
        </div>
      </div>
      <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-[10px] text-dim">
        <span>Load 1: {load[0] !== undefined ? load[0].toFixed(2) : '—'}</span>
        <span>5: {load[1] !== undefined ? load[1].toFixed(2) : '—'}</span>
        <span>15: {load[2] !== undefined ? load[2].toFixed(2) : '—'}</span>
      </div>
    </div>
  );
}

function MemoryCard({
  memory,
  history,
}: {
  memory: MonitorMemory | undefined;
  history: number[];
}) {
  const total = memory?.total ?? 0;
  const used = memory?.used ?? 0;
  const available = memory?.available ?? 0;
  const swapTotal = memory?.swap_total ?? 0;
  const swapUsed = memory?.swap_used ?? 0;
  return (
    <div className="rounded-xl border border-line bg-elev2/60 p-3">
      <div className="flex items-start justify-between gap-3">
        <div className="flex items-center gap-1.5 text-xs font-semibold text-fg">
          <span>内存</span>
        </div>
        <div className="text-right">
          <div className="font-mono text-lg font-semibold leading-none text-fg">
            {formatBytes(used)} / {formatBytes(total)}
          </div>
        </div>
      </div>
      <div className="mt-2">
        <Sparkline data={history} max={100} />
      </div>
      <div className="mt-2 grid grid-cols-2 gap-2 font-mono text-[10px]">
        <div className="rounded-md border border-line bg-elev px-2 py-1">
          <div className="text-faint">可用</div>
          <div className="mt-0.5 text-fg">{formatBytes(available)}</div>
        </div>
        <div className="rounded-md border border-line bg-elev px-2 py-1">
          <div className="text-faint">交换</div>
          <div className="mt-0.5 text-fg">
            {swapTotal > 0 ? `${formatBytes(swapUsed)} / ${formatBytes(swapTotal)}` : '未启用'}
          </div>
        </div>
      </div>
    </div>
  );
}

function NetworkCard({
  net,
  history,
}: {
  net: MonitorNet[] | undefined;
  history: number[];
}) {
  const list = net ?? [];
  const rxTotal = list.reduce((s, n) => s + (n.rx_rate || 0), 0);
  const txTotal = list.reduce((s, n) => s + (n.tx_rate || 0), 0);
  return (
    <div className="rounded-xl border border-line bg-elev2/60 p-3">
      <div className="flex items-start justify-between gap-3">
        <div className="flex items-center gap-1.5 text-xs font-semibold text-fg">
          <span>网络</span>
        </div>
        <div className="font-mono text-sm font-semibold leading-none text-fg">
          <span className="inline-flex items-center gap-0.5 text-ok">
            <ArrowDown className="h-3 w-3" />
            {formatRate(rxTotal)}
          </span>
          <span className="mx-2 text-faint">|</span>
          <span className="inline-flex items-center gap-0.5 text-warn">
            <ArrowUp className="h-3 w-3" />
            {formatRate(txTotal)}
          </span>
        </div>
      </div>
      <div className="mt-2">
        <Sparkline data={history} />
      </div>
      <div className="mt-2 space-y-1">
        {list.length === 0 && <div className="text-[10px] text-faint">暂无网卡数据</div>}
        {list.map((n) => (
          <div
            key={n.name}
            className="flex items-center justify-between gap-2 rounded-md border border-line bg-elev px-2 py-1 font-mono text-[10px]"
          >
            <span className="truncate text-fg" title={n.name}>
              {n.name}
            </span>
            <span className="flex shrink-0 items-center gap-2 text-dim">
              <span className="inline-flex items-center gap-0.5">
                <ArrowDown className="h-2.5 w-2.5 text-ok" />
                {formatRate(n.rx_rate || 0)}
              </span>
              <span className="inline-flex items-center gap-0.5">
                <ArrowUp className="h-2.5 w-2.5 text-warn" />
                {formatRate(n.tx_rate || 0)}
              </span>
            </span>
          </div>
        ))}
      </div>
    </div>
  );
}

function DiskCard({
  disks,
  history,
}: {
  disks: MonitorDisk[] | undefined;
  history: number[];
}) {
  const list = disks ?? [];
  const primary = primaryDisk(disks);
  const primaryPct = primary ? pct(primary.used, primary.total) : 0;
  return (
    <div className="rounded-xl border border-line bg-elev2/60 p-3">
      <div className="flex items-start justify-between gap-3">
        <div className="flex items-center gap-1.5 text-xs font-semibold text-fg">
          <span>磁盘</span>
        </div>
        <div className="text-right">
          <div className="font-mono text-2xl font-semibold leading-none text-fg">
            {primaryPct.toFixed(0)}%
          </div>
          <div className="mt-1 font-mono text-[10px] text-faint">
            {primary ? `${primary.mount} · ${primary.fstype}` : '暂无磁盘'}
          </div>
        </div>
      </div>
      <div className="mt-2">
        <Sparkline data={history} max={100} />
      </div>
      <div className="mt-2 space-y-2">
        {list.length === 0 && <div className="text-[10px] text-faint">暂无挂载点数据</div>}
        {list.map((d) => {
          const p = pct(d.used, d.total);
          return (
            <div key={`${d.device}-${d.mount}`}>
              <div className="flex items-center justify-between gap-2 text-[11px]">
                <span className="truncate font-mono text-fg" title={`${d.device} → ${d.mount}`}>
                  {d.mount}
                </span>
                <span className="shrink-0 font-mono text-[10px] text-dim">
                  {formatBytes(d.used)} / {formatBytes(d.total)} ({p.toFixed(0)}%)
                </span>
              </div>
              <div className="mt-1 h-1.5 w-full overflow-hidden rounded-full bg-elev">
                <div
                  className={`h-full rounded-full ${p > 90 ? 'bg-danger' : p > 75 ? 'bg-warn' : 'bg-accent'}`}
                  style={{ width: `${Math.max(1, p)}%` }}
                />
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}

export function MonitorDrawer({ host, onClose, onNotify }: Props) {
  const { style: drawerStyle, handleProps: drawerHandleProps } = useResizableDrawer(
    'wt-drawer-width-monitor',
    520,
  );
  const [snapshot, setSnapshot] = useState<MonitorSnapshot | null>(null);
  const [status, setStatus] = useState<ConnStatus>('connecting');
  const [error, setError] = useState<string | null>(null);
  const [info, setInfo] = useState<string | null>(null);
  const [page, setPage] = useState<'perf' | 'procs'>('perf');
  const [history, setHistory] = useState<{
    cpu: number[];
    mem: number[];
    net: number[];
    disk: number[];
  }>({ cpu: [], mem: [], net: [], disk: [] });

  const [procQuery, setProcQuery] = useState('');
  const [sortKey, setSortKey] = useState<SortKey>('cpu');
  const [sortDir, setSortDir] = useState<SortDir>('desc');
  const [killTarget, setKillTarget] = useState<MonitorProcess | null>(null);

  const wsRef = useRef<WebSocket | null>(null);

  useEffect(() => {
    let disposed = false;
    let socket: WebSocket | null = null;
    let retryTimer: number | undefined;
    let attempt = 0;

    setSnapshot(null);
    setError(null);
    setInfo(null);
    setStatus('connecting');
    setHistory({ cpu: [], mem: [], net: [], disk: [] });

    const connect = () => {
      if (disposed) return;
      setStatus('connecting');
      const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
      const url = `${proto}//${window.location.host}/ws/monitor?host_id=${encodeURIComponent(host.id)}`;
      const ws = new WebSocket(url);
      socket = ws;
      wsRef.current = ws;

      ws.addEventListener('open', () => {
        if (disposed) return;
        attempt = 0;
        setStatus('connected');
      });

      ws.addEventListener('message', (event) => {
        if (disposed) return;
        try {
          const msg = JSON.parse(event.data) as Record<string, unknown>;
          if (msg.type === 'snapshot') {
            const snap = msg as unknown as MonitorSnapshot;
            setSnapshot(snap);
            setError(null);
            const d = primaryDisk(snap.disks);
            const netSum = (snap.net ?? []).reduce(
              (s, n) => s + (n.rx_rate || 0) + (n.tx_rate || 0),
              0,
            );
            setHistory((prev) => ({
              cpu: [...prev.cpu, snap.cpu?.usage ?? 0].slice(-HISTORY_LEN),
              mem: [...prev.mem, pct(snap.memory?.used ?? 0, snap.memory?.total ?? 0)].slice(
                -HISTORY_LEN,
              ),
              net: [...prev.net, netSum].slice(-HISTORY_LEN),
              disk: [...prev.disk, d ? pct(d.used, d.total) : 0].slice(-HISTORY_LEN),
            }));
          } else if (msg.type === 'error') {
            setError(String(msg.error ?? '监控数据获取失败'));
          } else if (msg.type === 'info') {
            setInfo(String(msg.message ?? ''));
          }
        } catch {
          // ignore malformed frames
        }
      });

      ws.addEventListener('close', () => {
        if (disposed) return;
        setStatus('disconnected');
        const delay = BACKOFF[Math.min(attempt, BACKOFF.length - 1)];
        attempt += 1;
        retryTimer = window.setTimeout(connect, delay);
      });

      ws.addEventListener('error', () => {
        // close event drives reconnection
      });
    };

    connect();

    return () => {
      disposed = true;
      if (retryTimer) window.clearTimeout(retryTimer);
      if (socket && (socket.readyState === WebSocket.OPEN || socket.readyState === WebSocket.CONNECTING)) {
        socket.close();
      }
      wsRef.current = null;
    };
  }, [host.id]);

  const sendKill = (pid: number, signal: 'TERM' | 'KILL') => {
    const ws = wsRef.current;
    if (!ws || ws.readyState !== WebSocket.OPEN) {
      onNotify('监控连接未就绪，无法发送信号', 'error');
      return;
    }
    ws.send(JSON.stringify({ type: 'kill', pid, signal }));
    onNotify(`已向 PID ${pid} 发送 SIG${signal}`, 'success');
    setKillTarget(null);
  };

  const processes = snapshot?.processes ?? [];

  const filteredProcesses = useMemo(() => {
    const q = procQuery.trim().toLowerCase();
    const list = q
      ? processes.filter(
          (p) =>
            p.command.toLowerCase().includes(q) ||
            String(p.pid).includes(q) ||
            p.user.toLowerCase().includes(q),
        )
      : processes;
    const dir = sortDir === 'asc' ? 1 : -1;
    return [...list].sort((a, b) => {
      switch (sortKey) {
        case 'cpu':
          return (a.cpu - b.cpu) * dir || a.pid - b.pid;
        case 'mem':
          return (a.mem - b.mem) * dir || a.pid - b.pid;
        case 'pid':
          return (a.pid - b.pid) * dir;
        case 'name':
          return (
            processName(a.command).localeCompare(processName(b.command), undefined, {
              sensitivity: 'base',
            }) * dir
          );
      }
    });
  }, [processes, procQuery, sortKey, sortDir]);

  const toggleSort = (key: SortKey) => {
    if (sortKey === key) {
      setSortDir((d) => (d === 'asc' ? 'desc' : 'asc'));
    } else {
      setSortKey(key);
      setSortDir(key === 'name' || key === 'pid' ? 'asc' : 'desc');
    }
  };

  const statusMeta: Record<ConnStatus, { dot: string; text: string; label: string }> = {
    connecting: { dot: 'bg-warn animate-pulse', text: 'text-warn', label: '连接中' },
    connected: { dot: 'bg-ok', text: 'text-ok', label: '已连接' },
    disconnected: { dot: 'bg-danger', text: 'text-danger', label: '已断开' },
  };
  const sm = statusMeta[status];

  const SortHeader = ({
    label,
    k,
    className,
  }: {
    label: string;
    k: SortKey;
    className?: string;
  }) => (
    <button
      onClick={() => toggleSort(k)}
      className={`flex items-center gap-0.5 text-left font-semibold uppercase tracking-wide transition hover:text-fg ${
        sortKey === k ? 'text-accent' : 'text-faint'
      } ${className ?? ''}`}
    >
      {label}
      {sortKey === k &&
        (sortDir === 'asc' ? <ArrowUp className="h-2.5 w-2.5" /> : <ArrowDown className="h-2.5 w-2.5" />)}
    </button>
  );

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
          <div className="flex min-w-0 items-center gap-2 text-xs font-semibold text-fg">
            <Activity className="h-4 w-4 shrink-0 text-accent" />
            <span className="min-w-0 truncate">监控 · {snapshot?.hostname || host.name}</span>
            <span className={`flex shrink-0 items-center gap-1 text-[10px] font-medium ${sm.text}`}>
              <span className={`h-1.5 w-1.5 rounded-full ${sm.dot}`} />
              {sm.label}
            </span>
          </div>
          <div className="truncate font-mono text-[11px] text-faint">
            {host.username}@{host.hostname}:{host.port}
          </div>
        </div>
        <button
          onClick={onClose}
          title="关闭监控面板"
          className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg p-2 text-dim transition hover:bg-hover hover:text-fg sm:h-auto sm:w-auto sm:p-1"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      {/* Body: nav + content */}
      <div className="flex min-h-0 flex-1">
        <nav className="flex w-14 shrink-0 flex-col gap-1 border-r border-line bg-elev2/40 p-1.5 sm:w-16">
          <button
            onClick={() => setPage('perf')}
            className={`flex flex-col items-center gap-1 rounded-lg px-1 py-2 text-[10px] font-medium transition ${
              page === 'perf'
                ? 'bg-accent-soft text-accent'
                : 'text-dim hover:bg-hover hover:text-fg'
            }`}
          >
            <Gauge className="h-4 w-4" />
            性能
          </button>
          <button
            onClick={() => setPage('procs')}
            className={`flex flex-col items-center gap-1 rounded-lg px-1 py-2 text-[10px] font-medium transition ${
              page === 'procs'
                ? 'bg-accent-soft text-accent'
                : 'text-dim hover:bg-hover hover:text-fg'
            }`}
          >
            <ListTree className="h-4 w-4" />
            进程
          </button>
        </nav>

        <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
          {error && (
            <div className="mx-2.5 mt-2 flex items-start gap-2 rounded-lg border border-danger/30 bg-danger/10 px-2.5 py-2 text-[11px] text-danger">
              <XCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
              <span className="break-all">{error}</span>
            </div>
          )}
          {info && (
            <div className="mx-2.5 mt-2 rounded-lg border border-line bg-elev2 px-2.5 py-2 text-[11px] text-dim">
              {info}
            </div>
          )}

          {!snapshot ? (
            <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center text-xs text-faint">
              {status === 'connecting' ? (
                <>
                  <RefreshCw className="h-6 w-6 animate-spin text-accent" />
                  <span>正在连接监控…</span>
                </>
              ) : (
                <>
                  <XCircle className="h-6 w-6 text-danger" />
                  <span>还没收到监控数据，正在重连…</span>
                  <span className="text-[11px] text-faint">目前只支持 Linux 主机</span>
                </>
              )}
            </div>
          ) : page === 'perf' ? (
            <div className="min-h-0 flex-1 space-y-2.5 overflow-y-auto p-2.5">
              <CpuCard cpu={snapshot.cpu} history={history.cpu} />
              <MemoryCard memory={snapshot.memory} history={history.mem} />
              <NetworkCard net={snapshot.net} history={history.net} />
              <DiskCard disks={snapshot.disks} history={history.disk} />
            </div>
          ) : (
            <div className="flex min-h-0 flex-1 flex-col">
              <div className="border-b border-line p-2">
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-faint" />
                  <input
                    type="text"
                    value={procQuery}
                    onChange={(e) => setProcQuery(e.target.value)}
                    placeholder="搜索进程名、命令、PID 或用户..."
                    className="w-full rounded-md border border-line bg-bg py-1.5 pl-8 pr-2.5 text-xs text-fg placeholder-faint outline-none transition focus:border-accent"
                  />
                </div>
              </div>

              <div className="min-h-0 flex-1 overflow-x-auto">
                <div className="flex h-full min-w-[520px] flex-col">
              <div className="grid shrink-0 grid-cols-[minmax(0,1fr)_50px_58px_46px_46px_42px] items-center gap-1 border-b border-line bg-elev2/60 px-2.5 py-1.5 text-[10px]">
                <SortHeader label="名称 / 命令" k="name" />
                <SortHeader label="PID" k="pid" />
                <span className="text-[10px] font-semibold uppercase tracking-wide text-faint">用户</span>
                <SortHeader label="CPU%" k="cpu" className="justify-end" />
                <SortHeader label="内存%" k="mem" className="justify-end" />
                <span className="text-right text-[10px] font-semibold uppercase tracking-wide text-faint">
                  操作
                </span>
              </div>

              <div className="min-h-0 flex-1 overflow-y-auto">
                {filteredProcesses.map((p) => (
                  <div
                    key={p.pid}
                    className="grid grid-cols-[minmax(0,1fr)_50px_58px_46px_46px_42px] items-center gap-1 border-b border-line/60 px-2.5 py-1 font-mono text-[11px] transition hover:bg-hover"
                  >
                    <div className="min-w-0">
                      <div className="truncate text-fg" title={p.command}>
                        {p.command}
                      </div>
                      <div className="truncate text-[10px] text-faint" title={processName(p.command)}>
                        {processName(p.command)}
                      </div>
                    </div>
                    <span className="text-dim">{p.pid}</span>
                    <span className="truncate text-dim" title={p.user}>
                      {p.user}
                    </span>
                    <span
                      className={`text-right ${
                        p.cpu >= 50 ? 'text-danger' : p.cpu >= 10 ? 'text-warn' : 'text-fg'
                      }`}
                    >
                      {p.cpu.toFixed(1)}
                    </span>
                    <span className="text-right text-dim">{p.mem.toFixed(1)}</span>
                    <div className="flex justify-end">
                      <button
                        onClick={() => setKillTarget(p)}
                        title={`结束进程 ${p.pid}`}
                        className="rounded p-1.5 text-faint transition hover:bg-danger/15 hover:text-danger sm:p-0.5"
                      >
                        <XCircle className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>
                ))}
                {filteredProcesses.length === 0 && (
                  <div className="py-10 text-center text-xs text-faint">没有匹配的进程</div>
                )}
              </div>
                </div>
              </div>

              <div className="flex shrink-0 flex-wrap items-center justify-between gap-x-2 gap-y-0.5 border-t border-line px-2.5 py-1.5 text-[11px] text-faint">
                <span>
                  共 {processes.length} 个进程
                  {procQuery.trim() ? ` · 匹配 ${filteredProcesses.length} 个` : ''}
                </span>
              </div>
            </div>
          )}
        </div>
      </div>

      {/* Footer system info */}
      {snapshot && (
        <div className="grid shrink-0 grid-cols-1 gap-x-3 gap-y-1 border-t border-line bg-elev2/40 px-3.5 py-2 font-mono text-[10px] text-faint sm:grid-cols-2">
          <div className="truncate" title={snapshot.hostname}>
            <span className="text-dim">主机</span> {snapshot.hostname}
          </div>
          <div className="truncate" title={`${snapshot.os} · ${snapshot.kernel}`}>
            <span className="text-dim">系统</span> {snapshot.os} · {snapshot.kernel}
          </div>
          <div className="truncate">
            <span className="text-dim">运行</span> {formatUptime(snapshot.uptime_secs)}
          </div>
          <div className="truncate" title={snapshot.cpu?.model}>
            <span className="text-dim">CPU</span> {snapshot.cpu?.model || '—'}
          </div>
        </div>
      )}

      {/* Kill confirm */}
      {killTarget && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-4 backdrop-blur-sm">
          <div className="max-h-[92dvh] w-full max-w-sm overflow-y-auto rounded-2xl border border-line-strong bg-elev p-4 shadow-2xl sm:p-5">
            <h3 className="text-sm font-semibold text-fg">结束进程</h3>
            <p className="mt-1.5 text-xs text-dim">
              确定结束以下进程？
            </p>
            <div className="mt-2 rounded-lg border border-line bg-bg px-2.5 py-2 font-mono text-[11px] text-fg">
              <div>
                PID {killTarget.pid} · {killTarget.user} · CPU {killTarget.cpu.toFixed(1)}%
              </div>
              <div className="mt-1 break-all text-dim">{killTarget.command}</div>
            </div>
            <p className="mt-2 text-[11px] text-faint">
              SIGTERM 让进程正常退出；没响应再用 SIGKILL 强杀。
            </p>
            <div className="mt-4 flex flex-col gap-2 text-xs">
              <button
                onClick={() => sendKill(killTarget.pid, 'TERM')}
                className="rounded-lg bg-accent px-3 py-2 font-medium text-white transition hover:bg-accent-hover"
              >
                结束进程（SIGTERM）
              </button>
              <button
                onClick={() => sendKill(killTarget.pid, 'KILL')}
                className="rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 font-medium text-danger transition hover:bg-danger/20"
              >
                强制结束（SIGKILL）
              </button>
              <button
                onClick={() => setKillTarget(null)}
                className="rounded-lg border border-line px-3 py-2 text-dim transition hover:bg-hover hover:text-fg"
              >
                取消
              </button>
            </div>
          </div>
        </div>
      )}
      </div>
    </>
  );
}
