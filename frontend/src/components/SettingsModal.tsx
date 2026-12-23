import { useState, type FormEvent } from 'react';
import { Check, X } from 'lucide-react';
import { api } from '../api';
import { UI_THEMES } from '../themes';
import type { AppSettings } from '../types';

interface Props {
  settings: AppSettings;
  onUpdated: (next: AppSettings) => void;
  onClose: () => void;
  onNotify: (msg: string, tone?: 'success' | 'error') => void;
  onSelectTheme: (themeId: string) => Promise<void> | void;
}

export function SettingsModal({ settings, onUpdated, onClose, onNotify, onSelectTheme }: Props) {
  const [fontSize, setFontSize] = useState(settings.terminal_font_size);
  const [useHttps, setUseHttps] = useState(settings.use_https);
  const [certPath, setCertPath] = useState(settings.ssl_cert_path);
  const [keyPath, setKeyPath] = useState(settings.ssl_key_path);
  const [savingFont, setSavingFont] = useState(false);
  const [savingSsl, setSavingSsl] = useState(false);

  const handleSaveTerminal = async (e: FormEvent) => {
    e.preventDefault();
    setSavingFont(true);
    try {
      const res = await api.updateTerminalSettings(fontSize, settings.theme);
      onUpdated(res.settings);
      onNotify(res.message || '终端字体大小已更新', 'success');
    } catch (err) {
      onNotify(err instanceof Error ? err.message : '保存终端设置失败', 'error');
    } finally {
      setSavingFont(false);
    }
  };

  const handleToggleHttps = async (checked: boolean) => {
    setUseHttps(checked);
    try {
      const res = await api.updateHttps(checked);
      onUpdated(res.settings);
      onNotify(res.message, 'success');
    } catch (err) {
      setUseHttps(!checked);
      onNotify(err instanceof Error ? err.message : '更新 HTTPS 设置失败', 'error');
    }
  };

  const handleSaveSsl = async (e: FormEvent) => {
    e.preventDefault();
    setSavingSsl(true);
    try {
      const res = await api.updateSsl(certPath, keyPath);
      onUpdated(res.settings);
      onNotify(res.message, 'success');
    } catch (err) {
      onNotify(err instanceof Error ? err.message : '保存 SSL 证书路径失败', 'error');
    } finally {
      setSavingSsl(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-3 backdrop-blur-sm sm:p-4">
      <div className="flex max-h-[92dvh] w-full max-w-2xl flex-col rounded-2xl border border-line-strong bg-elev shadow-2xl">
        <div className="flex items-center justify-between gap-2 border-b border-line px-4 py-3 sm:px-5 sm:py-4">
          <h2 className="min-w-0 truncate text-base font-semibold text-fg">系统与终端设置</h2>
          <button
            onClick={onClose}
            title="关闭"
            className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg p-2 text-dim transition hover:bg-hover hover:text-fg sm:h-auto sm:w-auto sm:p-1"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="min-h-0 flex-1 space-y-6 overflow-y-auto p-3 text-xs sm:p-5">
          {/* UI theme picker */}
          <div className="space-y-3">
            <div className="flex items-center gap-2 text-sm font-medium text-fg">
              <span>配色主题</span>
            </div>
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              {UI_THEMES.map((t) => {
                const selected = settings.theme === t.id;
                return (
                  <button
                    key={t.id}
                    type="button"
                    onClick={() => onSelectTheme(t.id)}
                    className={`group relative flex flex-col gap-2 rounded-xl border p-3 text-left transition ${
                      selected
                        ? 'border-accent bg-selected shadow-sm ring-2 ring-accent-ring'
                        : 'border-line bg-bg hover:border-accent-ring hover:bg-elev2'
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-sm font-semibold text-fg">{t.label}</span>
                      {selected && (
                        <span className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-accent text-white">
                          <Check className="h-3 w-3" />
                        </span>
                      )}
                    </div>
                    <div className="flex h-7 w-full overflow-hidden rounded-md border border-line">
                      {t.swatches.map((c) => (
                        <span key={c} className="h-full flex-1" style={{ backgroundColor: c }} />
                      ))}
                    </div>
                    <div className="flex items-center justify-end gap-2">
                      <span
                        className="hidden h-4 w-4 shrink-0 rounded-sm border border-line-strong sm:block"
                        style={{ backgroundColor: t.terminal.background as string }}
                        title="终端背景色"
                      />
                    </div>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Terminal font */}
          <form onSubmit={handleSaveTerminal} className="space-y-4 border-t border-line pt-5">
            <div className="max-w-sm">
              <label className="mb-1.5 block text-dim">字体大小 ({fontSize}px)</label>
              <input
                type="range"
                min={11}
                max={24}
                value={fontSize}
                onChange={(e) => setFontSize(Number(e.target.value))}
                className="mt-2 w-full accent-[var(--accent)]"
              />
              <div className="mt-2 flex justify-between text-[10px] text-faint">
                <span>11px</span>
                <span>14px (推荐)</span>
                <span>24px</span>
              </div>
            </div>

            <button
              type="submit"
              disabled={savingFont}
              className="rounded-lg bg-accent px-4 py-2 font-medium text-white transition hover:bg-accent-hover disabled:opacity-50"
            >
              {savingFont ? '保存中...' : '应用字体大小'}
            </button>
          </form>

          {/* HTTPS / TLS */}
          <div className="space-y-4 border-t border-line pt-5">
            <div className="flex items-center gap-2 text-sm font-medium text-fg">
              <span>HTTPS 与 TLS 证书</span>
            </div>

            <div className="flex items-center justify-between gap-3 rounded-xl border border-line bg-bg p-3 sm:p-3.5">
              <div className="min-w-0">
                <div className="font-medium text-fg">启用 HTTPS 监听</div>
                <div className="mt-0.5 text-[11px] text-dim">
                  填好 PEM 证书和私钥，重启服务后生效
                </div>
              </div>
              <label className="relative inline-flex cursor-pointer items-center">
                <input
                  type="checkbox"
                  checked={useHttps}
                  onChange={(e) => handleToggleHttps(e.target.checked)}
                  className="peer sr-only"
                />
                <div className="h-6 w-11 rounded-full bg-elev2 ring-1 ring-line-strong transition peer-checked:bg-ok after:absolute after:left-0.5 after:top-0.5 after:h-5 after:w-5 after:rounded-full after:bg-white after:transition peer-checked:after:translate-x-5" />
              </label>
            </div>

            <form onSubmit={handleSaveSsl} className="space-y-3">
              <div>
                <label className="mb-1 block text-dim">证书路径 (cert.pem)</label>
                <input
                  type="text"
                  required
                  value={certPath}
                  onChange={(e) => setCertPath(e.target.value)}
                  className="w-full rounded-lg border border-line bg-bg px-3 py-2 font-mono text-fg outline-none transition focus:border-accent"
                />
              </div>
              <div>
                <label className="mb-1 block text-dim">私钥路径 (key.pem)</label>
                <input
                  type="text"
                  required
                  value={keyPath}
                  onChange={(e) => setKeyPath(e.target.value)}
                  className="w-full rounded-lg border border-line bg-bg px-3 py-2 font-mono text-fg outline-none transition focus:border-accent"
                />
              </div>
              <button
                type="submit"
                disabled={savingSsl}
                className="rounded-lg border border-ok/40 bg-ok/10 px-4 py-2 font-medium text-ok transition hover:bg-ok/20 disabled:opacity-50"
              >
                {savingSsl ? '保存中...' : '保存证书路径'}
              </button>
            </form>
          </div>
        </div>
      </div>
    </div>
  );
}
