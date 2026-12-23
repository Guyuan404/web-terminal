import { useState, type FormEvent } from 'react';
import { KeyRound, Lock, X, Zap } from 'lucide-react';
import type { AuthType, QuickConnectConfig } from '../types';

interface Props {
  onClose: () => void;
  onConnect: (cfg: QuickConnectConfig) => void;
}

export function QuickConnectModal({ onClose, onConnect }: Props) {
  const [hostname, setHostname] = useState('');
  const [port, setPort] = useState('22');
  const [username, setUsername] = useState('root');
  const [authType, setAuthType] = useState<AuthType>('password');
  const [password, setPassword] = useState('');
  const [privateKey, setPrivateKey] = useState('');
  const [passphrase, setPassphrase] = useState('');

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    onConnect({
      hostname: hostname.trim(),
      port: parseInt(port, 10) || 22,
      username: username.trim(),
      auth_type: authType,
      password: authType === 'password' ? password : undefined,
      private_key: authType === 'key' ? privateKey : undefined,
      passphrase: authType === 'key' && passphrase ? passphrase : undefined,
    });
    onClose();
  };

  const inputCls =
    'w-full rounded-lg border border-line bg-bg px-3 py-2 text-fg outline-none transition placeholder-faint focus:border-accent';

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-3 backdrop-blur-sm sm:p-4">
      <div className="flex max-h-[92dvh] w-full max-w-lg flex-col rounded-2xl border border-line-strong bg-elev shadow-2xl">
        <div className="flex items-center justify-between gap-2 border-b border-line px-4 py-3 sm:px-5 sm:py-4">
          <div className="flex min-w-0 items-center gap-2 text-base font-semibold text-fg">
            <Zap className="h-4 w-4 shrink-0 text-warn" />
            <span className="truncate">临时连接</span>
          </div>
          <button
            onClick={onClose}
            title="关闭"
            className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg p-2 text-dim transition hover:bg-hover hover:text-fg sm:h-auto sm:w-auto sm:p-1"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="min-h-0 flex-1 space-y-4 overflow-y-auto p-3 text-xs sm:p-5">
          <div className="grid grid-cols-2 gap-3 sm:grid-cols-12">
            <div className="col-span-2 sm:col-span-6">
              <label className="mb-1 block text-dim">主机地址 *</label>
              <input
                type="text"
                required
                autoFocus
                value={hostname}
                onChange={(e) => setHostname(e.target.value)}
                placeholder="127.0.0.1"
                className={`${inputCls} font-mono`}
              />
            </div>
            <div className="col-span-1 sm:col-span-3">
              <label className="mb-1 block text-dim">端口</label>
              <input
                type="number"
                min={1}
                max={65535}
                value={port}
                onChange={(e) => setPort(e.target.value)}
                className={`${inputCls} font-mono`}
              />
            </div>
            <div className="col-span-1 sm:col-span-3">
              <label className="mb-1 block text-dim">用户名 *</label>
              <input
                type="text"
                required
                value={username}
                onChange={(e) => setUsername(e.target.value)}
                className={`${inputCls} font-mono`}
              />
            </div>
          </div>

          <div className="grid grid-cols-2 gap-2">
            <button
              type="button"
              onClick={() => setAuthType('password')}
              className={`flex items-center justify-center gap-1.5 rounded-lg border py-2 font-medium transition ${
                authType === 'password'
                  ? 'border-accent bg-accent-soft text-accent'
                  : 'border-line bg-bg text-dim hover:text-fg'
              }`}
            >
              <Lock className="h-3.5 w-3.5" />
              密码
            </button>
            <button
              type="button"
              onClick={() => setAuthType('key')}
              className={`flex items-center justify-center gap-1.5 rounded-lg border py-2 font-medium transition ${
                authType === 'key'
                  ? 'border-accent bg-accent-soft text-accent'
                  : 'border-line bg-bg text-dim hover:text-fg'
              }`}
            >
              <KeyRound className="h-3.5 w-3.5" />
              SSH 私钥
            </button>
          </div>

          {authType === 'password' ? (
            <div>
              <label className="mb-1 block text-dim">SSH 密码 *</label>
              <input
                type="password"
                required
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                className={inputCls}
              />
            </div>
          ) : (
            <div className="space-y-3">
              <div>
                <label className="mb-1 block text-dim">私钥内容 *</label>
                <textarea
                  rows={4}
                  required
                  value={privateKey}
                  onChange={(e) => setPrivateKey(e.target.value)}
                  placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
                  className={`${inputCls} p-2.5 font-mono text-[11px]`}
                />
              </div>
              <div>
                <label className="mb-1 block text-dim">私钥口令（可选）</label>
                <input
                  type="password"
                  value={passphrase}
                  onChange={(e) => setPassphrase(e.target.value)}
                  className={inputCls}
                />
              </div>
            </div>
          )}

          <div className="flex flex-wrap justify-end gap-2 border-t border-line pt-4">
            <button
              type="button"
              onClick={onClose}
              className="rounded-lg border border-line px-4 py-2 text-dim transition hover:bg-hover hover:text-fg"
            >
              取消
            </button>
            <button
              type="submit"
              className="rounded-lg bg-accent px-5 py-2 font-medium text-white transition hover:bg-accent-hover"
            >
              立即连接
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
