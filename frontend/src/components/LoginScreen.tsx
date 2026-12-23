import { useState, type FormEvent } from 'react';
import { Lock, ShieldCheck, User } from 'lucide-react';
import { api } from '../api';
import type { AuthState } from '../types';

interface Props {
  onSuccess: (auth: AuthState) => void;
  setupRequired?: boolean;
}

export function LoginScreen({ onSuccess, setupRequired = false }: Props) {
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    if (setupRequired) {
      if (!username.trim()) {
        setError('请输入用户名');
        return;
      }
      if (password.length < 6) {
        setError('密码至少需要 6 位');
        return;
      }
      if (password !== confirmPassword) {
        setError('两次输入的密码不一致');
        return;
      }
    }
    setLoading(true);
    try {
      const auth = setupRequired
        ? await api.setup(username.trim(), password)
        : await api.login(username, password);
      onSuccess(auth);
    } catch (err) {
      setError(
        err instanceof Error ? err.message : setupRequired ? '创建账号失败' : '登录失败',
      );
    } finally {
      setLoading(false);
    }
  }

  const inputClass =
    'w-full rounded-lg border border-line bg-bg py-2.5 pl-9 pr-3 text-sm text-fg placeholder-faint outline-none transition focus:border-accent focus:ring-2 focus:ring-accent-ring';

  return (
    <div className="relative flex h-full w-full items-center justify-center overflow-hidden bg-bg p-4">
      <div className="pointer-events-none absolute -top-40 left-1/2 h-96 w-[44rem] -translate-x-1/2 rounded-full bg-accent-soft blur-3xl" />

      <div className="relative w-full max-w-md rounded-2xl border border-line bg-elev/95 p-5 shadow-2xl backdrop-blur-xl sm:p-8">
        <div className="mb-6 flex flex-col items-center text-center sm:mb-7">
          <div className="mb-4 flex h-12 w-12 items-center justify-center rounded-xl border border-accent-ring bg-accent font-mono text-base font-bold text-white shadow-lg">
            &gt;_
          </div>
          <h1 className="text-lg font-semibold tracking-tight text-fg sm:text-xl">Web Terminal</h1>
          <p className="mt-1 text-sm text-dim">
            Rust 写的 SSH 终端，支持多标签和 SFTP
          </p>
        </div>

        {setupRequired && (
          <div className="mb-5 flex items-start gap-2.5 rounded-lg border border-accent-ring bg-accent-soft px-3.5 py-2.5">
            <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-accent" />
            <div className="text-left">
              <p className="text-sm font-medium text-fg">首次使用，创建管理员账号</p>
              <p className="mt-0.5 text-xs text-dim">
                还没有设置登录账号，请创建管理员用户名和密码
              </p>
            </div>
          </div>
        )}

        {error && (
          <div className="mb-5 rounded-lg border border-danger/40 bg-danger/10 px-3.5 py-2.5 text-sm text-danger">
            {error}
          </div>
        )}

        <form onSubmit={handleSubmit} className="space-y-4">
          <div>
            <label htmlFor="username" className="mb-1.5 block text-xs font-medium text-fg">
              用户名
            </label>
            <div className="relative">
              <User className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-faint" />
              <input
                id="username"
                type="text"
                value={username}
                onChange={(e) => setUsername(e.target.value)}
                placeholder={setupRequired ? '管理员用户名' : '用户名'}
                autoComplete="username"
                autoFocus={setupRequired}
                required
                className={inputClass}
              />
            </div>
          </div>

          <div>
            <label htmlFor="password" className="mb-1.5 block text-xs font-medium text-fg">
              密码
            </label>
            <div className="relative">
              <Lock className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-faint" />
              <input
                id="password"
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder={setupRequired ? '至少 6 位' : '密码'}
                autoComplete={setupRequired ? 'new-password' : 'current-password'}
                autoFocus={!setupRequired}
                required
                className={inputClass}
              />
            </div>
          </div>

          {setupRequired && (
            <div>
              <label htmlFor="confirm-password" className="mb-1.5 block text-xs font-medium text-fg">
                确认密码
              </label>
              <div className="relative">
                <Lock className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-faint" />
                <input
                  id="confirm-password"
                  type="password"
                  value={confirmPassword}
                  onChange={(e) => setConfirmPassword(e.target.value)}
                  placeholder="再次输入密码"
                  autoComplete="new-password"
                  required
                  className={inputClass}
                />
              </div>
            </div>
          )}

          <button
            type="submit"
            disabled={loading}
            className="mt-2 flex w-full items-center justify-center gap-2 rounded-lg bg-accent py-2.5 text-sm font-medium text-white shadow-lg transition hover:bg-accent-hover disabled:cursor-not-allowed disabled:opacity-60"
          >
            {loading
              ? setupRequired
                ? '正在创建...'
                : '正在验证...'
              : setupRequired
                ? '创建账号并登录'
                : '登录'}
          </button>
        </form>

        <div className="mt-6 border-t border-line pt-4">
          <div className="flex flex-wrap items-center justify-center gap-1.5 text-center text-xs text-faint">
            <ShieldCheck className="h-3.5 w-3.5 shrink-0 text-ok" />
            <span>凭据加密存储，带 CSRF 校验和会话轮换</span>
          </div>
          <p className="mt-2 text-center text-[11px] leading-relaxed text-faint">
            忘记密码？可在容器内执行{' '}
            <code className="break-all rounded bg-bg px-1.5 py-0.5 font-mono text-[10px] text-dim">
              docker exec web-terminal /app/web-terminal reset-password
            </code>
          </p>
        </div>
      </div>
    </div>
  );
}
