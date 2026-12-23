import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from 'react';
import { Terminal as XTerm } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { WebLinksAddon } from '@xterm/addon-web-links';
import { Bug, FolderOpen, Power, RefreshCw, Trash2, X } from 'lucide-react';
import { getTerminalTheme } from '../themes';
import type { QuickConnectConfig, TabConnectionStatus } from '../types';

export interface TerminalPaneHandle {
  sendCommand: (command: string, execute: boolean) => void;
  focus: () => void;
}

export interface SessionAttachedInfo {
  session_id: string;
  title: string;
  subtitle: string;
  host_id: string | null;
  status: TabConnectionStatus;
}

interface Props {
  tabId: string;
  isActive: boolean;
  hostId?: string;
  quickConfig?: QuickConnectConfig;
  sessionId?: string;
  fontSize: number;
  themeId: string;
  onStatusChange: (tabId: string, status: TabConnectionStatus) => void;
  onSessionAttached: (tabId: string, info: SessionAttachedInfo) => void;
  onOpenSftp?: () => void;
}

export const TerminalPane = forwardRef<TerminalPaneHandle, Props>(function TerminalPane(
  {
    tabId,
    isActive,
    hostId,
    quickConfig,
    sessionId,
    fontSize,
    themeId,
    onStatusChange,
    onSessionAttached,
    onOpenSftp,
  },
  ref,
) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const termRef = useRef<XTerm | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const wsRef = useRef<WebSocket | null>(null);
  const connectedRef = useRef(false);
  const sessionIdRef = useRef<string | undefined>(sessionId);
  const attachedSessionIdRef = useRef<string | null>(null);
  const attachedOnceRef = useRef(false);
  sessionIdRef.current = sessionId;

  const [status, setStatus] = useState<TabConnectionStatus>('connecting');
  const [showLogs, setShowLogs] = useState(false);
  const [logs, setLogs] = useState<string[]>([]);
  const [reconnectSeq, setReconnectSeq] = useState(0);

  const appendLog = (msg: string) => {
    const time = new Date().toLocaleTimeString();
    setLogs((prev) => [...prev.slice(-150), `[${time}] ${msg}`]);
  };

  const updateStatus = (next: TabConnectionStatus) => {
    setStatus(next);
    onStatusChange(tabId, next);
  };

  const isTerminalEmpty = () => {
    const term = termRef.current;
    if (!term) return false;
    const buf = term.buffer.active;
    if (buf.length > 1 || buf.cursorY > 0) return false;
    const line = buf.getLine(0);
    return !line || line.translateToString(true).trim() === '';
  };

  useImperativeHandle(ref, () => ({
    sendCommand(command: string, execute: boolean) {
      if (wsRef.current && wsRef.current.readyState === WebSocket.OPEN && connectedRef.current) {
        const payload = execute ? `${command}\r` : command;
        wsRef.current.send(JSON.stringify({ type: 'data', data: payload }));
        termRef.current?.focus();
      }
    },
    focus() {
      termRef.current?.focus();
    },
  }));

  // Initialize xterm once
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;

    const term = new XTerm({
      cursorBlink: true,
      cursorStyle: 'bar',
      fontSize,
      fontFamily:
        '"JetBrains Mono", "Cascadia Code", "Fira Code", Menlo, Monaco, Consolas, monospace',
      theme: getTerminalTheme(themeId),
      scrollback: 5000,
    });
    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);
    term.loadAddon(new WebLinksAddon());
    term.open(el);
    fitAddon.fit();

    termRef.current = term;
    fitRef.current = fitAddon;

    const disposable = term.onData((data) => {
      if (wsRef.current && wsRef.current.readyState === WebSocket.OPEN && connectedRef.current) {
        wsRef.current.send(JSON.stringify({ type: 'data', data }));
      }
    });

    const observer = new ResizeObserver(() => {
      if (!fitRef.current || !termRef.current) return;
      try {
        fitRef.current.fit();
        if (wsRef.current && wsRef.current.readyState === WebSocket.OPEN && connectedRef.current) {
          wsRef.current.send(
            JSON.stringify({
              type: 'resize',
              cols: termRef.current.cols,
              rows: termRef.current.rows,
            }),
          );
        }
      } catch {
        // Ignore resize errors while hidden
      }
    });
    observer.observe(el);

    return () => {
      observer.disconnect();
      disposable.dispose();
      term.dispose();
      termRef.current = null;
      fitRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Apply live theme & font size changes
  useEffect(() => {
    const term = termRef.current;
    if (!term) return;
    term.options.fontSize = fontSize;
    term.options.theme = getTerminalTheme(themeId);
    if (isActive && fitRef.current) {
      fitRef.current.fit();
    }
  }, [fontSize, themeId, isActive]);

  // Refit & focus whenever this tab becomes active
  useEffect(() => {
    if (!isActive) return;
    const timer = window.setTimeout(() => {
      if (fitRef.current && termRef.current) {
        fitRef.current.fit();
        termRef.current.focus();
        if (wsRef.current && wsRef.current.readyState === WebSocket.OPEN && connectedRef.current) {
          wsRef.current.send(
            JSON.stringify({
              type: 'resize',
              cols: termRef.current.cols,
              rows: termRef.current.rows,
            }),
          );
        }
      }
    }, 30);
    return () => window.clearTimeout(timer);
  }, [isActive]);

  // Manage WebSocket SSH session lifecycle
  useEffect(() => {
    let closedByCleanup = false;
    connectedRef.current = false;
    updateStatus('connecting');

    const wsProtocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const ws = new WebSocket(`${wsProtocol}//${window.location.host}/ws/terminal`);
    wsRef.current = ws;

    ws.addEventListener('open', () => {
      const cols = termRef.current?.cols ?? 100;
      const rows = termRef.current?.rows ?? 30;
      const attachId = attachedSessionIdRef.current ?? sessionIdRef.current;

      if (attachId) {
        appendLog('WebSocket 已连接，正在挂载已有会话...');
        ws.send(
          JSON.stringify({
            type: 'attach_session',
            session_id: attachId,
            cols,
            rows,
          }),
        );
        return;
      }

      appendLog('WebSocket 已连接，正在发起 SSH 握手...');

      if (hostId) {
        ws.send(JSON.stringify({ type: 'connect_host', host_id: hostId, cols, rows }));
      } else if (quickConfig) {
        ws.send(
          JSON.stringify({
            type: 'connect_ssh',
            hostname: quickConfig.hostname,
            port: quickConfig.port,
            username: quickConfig.username,
            auth_type: quickConfig.auth_type,
            password: quickConfig.password,
            private_key: quickConfig.private_key,
            passphrase: quickConfig.passphrase,
            cols,
            rows,
          }),
        );
      }
    });

    ws.addEventListener('message', (event) => {
      try {
        const msg = JSON.parse(event.data);
        switch (msg.type) {
          case 'debug_info':
            appendLog(msg.message);
            break;
          case 'session_attached': {
            const info: SessionAttachedInfo = {
              session_id: String(msg.session_id),
              title: typeof msg.title === 'string' ? msg.title : '',
              subtitle: typeof msg.subtitle === 'string' ? msg.subtitle : '',
              host_id: msg.host_id ?? null,
              status: (msg.status as TabConnectionStatus) || 'connecting',
            };
            attachedSessionIdRef.current = info.session_id;
            onSessionAttached(tabId, info);
            appendLog(`会话已挂载: ${info.session_id}`);

            const scrollback = typeof msg.scrollback === 'string' ? msg.scrollback : '';
            if (!attachedOnceRef.current) {
              attachedOnceRef.current = true;
              if (scrollback) termRef.current?.write(scrollback);
            } else if (scrollback && isTerminalEmpty()) {
              termRef.current?.write(scrollback);
            }

            if (info.status === 'connected') {
              connectedRef.current = true;
              updateStatus('connected');
              fitRef.current?.fit();
              if (termRef.current) {
                ws.send(
                  JSON.stringify({
                    type: 'resize',
                    cols: termRef.current.cols,
                    rows: termRef.current.rows,
                  }),
                );
                if (isActive) termRef.current.focus();
              }
            } else if (info.status === 'connecting') {
              connectedRef.current = false;
              updateStatus('connecting');
            } else if (info.status === 'disconnected') {
              connectedRef.current = false;
              updateStatus('disconnected');
            } else {
              connectedRef.current = false;
              updateStatus('error');
            }
            break;
          }
          case 'ssh_connected':
            connectedRef.current = true;
            updateStatus('connected');
            appendLog(`SSH 连接成功: ${msg.label || ''}`);
            fitRef.current?.fit();
            if (termRef.current) {
              ws.send(
                JSON.stringify({
                  type: 'resize',
                  cols: termRef.current.cols,
                  rows: termRef.current.rows,
                }),
              );
              if (isActive) termRef.current.focus();
            }
            break;
          case 'ssh_error':
            connectedRef.current = false;
            updateStatus('error');
            appendLog(`SSH 错误: ${msg.error}`);
            termRef.current?.write(`\r\n\x1b[31m*** 连接失败: ${msg.error} ***\x1b[0m\r\n`);
            break;
          case 'ssh_disconnected':
            connectedRef.current = false;
            updateStatus('disconnected');
            appendLog(msg.reason || 'SSH 连接已断开');
            termRef.current?.write(
              `\r\n\x1b[33m*** ${msg.reason || 'SSH 连接已断开'} ***\x1b[0m\r\n`,
            );
            break;
          case 'output':
            termRef.current?.write(msg.output);
            break;
        }
      } catch {
        appendLog('收到无法解析的消息');
      }
    });

    ws.addEventListener('close', () => {
      if (closedByCleanup) return;
      connectedRef.current = false;
      setStatus((prev) => {
        const next = prev === 'error' ? 'error' : 'disconnected';
        onStatusChange(tabId, next);
        return next;
      });
      appendLog('WebSocket 连接已关闭');
    });

    ws.addEventListener('error', () => {
      if (closedByCleanup) return;
      appendLog('WebSocket 通信异常');
    });

    return () => {
      closedByCleanup = true;
      connectedRef.current = false;
      if (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING) {
        ws.close();
      }
      wsRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reconnectSeq]);

  const handleDisconnect = () => {
    if (wsRef.current && wsRef.current.readyState === WebSocket.OPEN) {
      wsRef.current.send(JSON.stringify({ type: 'disconnect_ssh' }));
    }
  };

  const handleReconnect = () => {
    const ws = wsRef.current;
    if (ws && ws.readyState === WebSocket.OPEN && attachedSessionIdRef.current) {
      termRef.current?.write('\r\n\x1b[36m*** 正在重新连接... ***\x1b[0m\r\n');
      ws.send(JSON.stringify({ type: 'reconnect_ssh' }));
      return;
    }
    termRef.current?.write('\r\n\x1b[36m*** 正在重新连接... ***\x1b[0m\r\n');
    setReconnectSeq((n) => n + 1);
  };

  const termTheme = getTerminalTheme(themeId);

  return (
    <div className={isActive ? 'flex h-full flex-1 flex-col min-h-0' : 'hidden'}>
      {/* Session action bar */}
      <div className="flex flex-wrap items-center justify-between gap-1 border-b border-line bg-elev px-2 py-1.5 text-xs sm:px-3">
        <div className="flex min-w-0 items-center gap-2">
          <span
            className={`h-2 w-2 shrink-0 rounded-full ${
              status === 'connected'
                ? 'bg-ok'
                : status === 'connecting'
                  ? 'animate-pulse bg-warn'
                  : 'bg-danger'
            }`}
          />
          <span className="truncate text-dim">
            {status === 'connected'
              ? '已连接'
              : status === 'connecting'
                ? '正在连接...'
                : status === 'error'
                  ? '连接失败'
                  : '已断开'}
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-1 sm:gap-1.5">
          {hostId && onOpenSftp && (
            <button
              onClick={onOpenSftp}
              title="SFTP 文件"
              className="flex h-8 items-center gap-1 rounded-md border border-line bg-elev2 px-2 text-dim transition hover:border-accent-ring hover:text-fg sm:h-auto sm:py-1"
            >
              <FolderOpen className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">SFTP 文件</span>
            </button>
          )}
          <button
            onClick={handleReconnect}
            title="重连"
            className="flex h-8 items-center gap-1 rounded-md border border-line bg-elev2 px-2 text-dim transition hover:border-accent-ring hover:text-fg sm:h-auto sm:py-1"
          >
            <RefreshCw className="h-3.5 w-3.5" />
            <span className="hidden sm:inline">重连</span>
          </button>
          <button
            onClick={handleDisconnect}
            disabled={status !== 'connected'}
            title="断开"
            className="flex h-8 items-center gap-1 rounded-md border border-line bg-elev2 px-2 text-dim transition hover:border-danger/40 hover:text-danger disabled:opacity-40 sm:h-auto sm:py-1"
          >
            <Power className="h-3.5 w-3.5" />
            <span className="hidden sm:inline">断开</span>
          </button>
          <button
            onClick={() => termRef.current?.clear()}
            title="清空屏幕"
            className="flex h-8 w-8 items-center justify-center rounded-md border border-line bg-elev2 p-1 text-dim transition hover:border-accent-ring hover:text-fg sm:h-auto sm:w-auto"
          >
            <Trash2 className="h-3.5 w-3.5" />
          </button>
          <button
            onClick={() => setShowLogs((v) => !v)}
            title="连接日志"
            className={`flex h-8 w-8 items-center justify-center rounded-md border px-2 py-1 transition sm:h-auto sm:w-auto ${
              showLogs
                ? 'border-accent-ring bg-accent-soft text-accent'
                : 'border-line bg-elev2 text-dim hover:text-fg'
            }`}
          >
            <Bug className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {/* Main terminal viewport + optional collapsible debug drawer */}
      <div className="relative flex min-h-0 min-w-0 flex-1">
        <div
          ref={containerRef}
          className="h-full min-w-0 flex-1 overflow-hidden"
          style={{ backgroundColor: termTheme.background }}
        />

        {showLogs && (
          <div className="absolute inset-0 z-10 flex w-full flex-col border-l border-line bg-bg sm:static sm:z-auto sm:w-72 sm:shrink-0">
            <div className="flex items-center justify-between border-b border-line px-3 py-2 text-xs font-medium text-dim">
              <span>连接日志</span>
              <div className="flex items-center gap-2">
                <button
                  onClick={() => setLogs([])}
                  className="rounded px-1.5 py-1 text-[11px] text-faint hover:text-fg"
                >
                  清空
                </button>
                <button
                  onClick={() => setShowLogs(false)}
                  title="关闭日志"
                  className="rounded p-1 text-faint hover:text-fg sm:hidden"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
            <div className="flex-1 space-y-1.5 overflow-y-auto p-2.5 font-mono text-[11px] text-faint">
              {logs.map((line, idx) => (
                <div key={idx} className="break-all border-b border-line pb-1">
                  {line}
                </div>
              ))}
            </div>
          </div>
        )}
      </div>
    </div>
  );
});
