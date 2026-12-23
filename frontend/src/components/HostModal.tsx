import { useState, type ChangeEvent, type FormEvent } from 'react';
import { Activity, KeyRound, Lock, Upload, X } from 'lucide-react';
import { api } from '../api';
import type { AuthType, HostItem } from '../types';

interface Props {
  host: HostItem | null;
  existingGroups: string[];
  onClose: () => void;
  onSaved: () => void;
  onNotify: (msg: string, tone?: 'success' | 'error') => void;
}

const inputCls =
  'w-full rounded-lg border border-line bg-bg px-3 py-2 text-fg placeholder-faint outline-none transition focus:border-accent';

export function HostModal({ host, existingGroups, onClose, onSaved, onNotify }: Props) {
  const isEdit = host !== null;

  const [name, setName] = useState(host?.name ?? '');
  const [groupName, setGroupName] = useState(host?.group_name ?? '默认分组');
  const [tagsText, setTagsText] = useState(host?.tags.join(', ') ?? '');
  const [hostname, setHostname] = useState(host?.hostname ?? '');
  const [port, setPort] = useState(String(host?.port ?? 22));
  const [username, setUsername] = useState(host?.username ?? 'root');
  const [authType, setAuthType] = useState<AuthType>(host?.auth_type ?? 'password');
  const [password, setPassword] = useState('');
  const [privateKey, setPrivateKey] = useState('');
  const [passphrase, setPassphrase] = useState('');
  const [notes, setNotes] = useState(host?.notes ?? '');
  const [saving, setSaving] = useState(false);
  const [probing, setProbing] = useState(false);
  const [probeMsg, setProbeMsg] = useState<string | null>(null);

  const handleKeyFile = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const text = await file.text();
    setPrivateKey(text);
  };

  const handleTestTcp = async () => {
    if (!hostname.trim()) return;
    setProbing(true);
    setProbeMsg(null);
    try {
      const res = await api.testConnection(hostname.trim(), parseInt(port, 10) || 22);
      setProbeMsg(res.port_check);
    } catch (err) {
      setProbeMsg(err instanceof Error ? err.message : '探测失败');
    } finally {
      setProbing(false);
    }
  };

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      const tags = tagsText
        .split(/[,，]/)
        .map((t) => t.trim())
        .filter(Boolean);
      const payload = {
        name: name.trim(),
        group_name: groupName.trim() || '默认分组',
        tags,
        hostname: hostname.trim(),
        port: parseInt(port, 10) || 22,
        username: username.trim(),
        auth_type: authType,
        password: password || undefined,
        private_key: privateKey || undefined,
        passphrase: passphrase || undefined,
        notes: notes.trim(),
      };

      if (isEdit && host) {
        await api.updateHost(host.id, payload);
        onNotify(`已更新主机 ${payload.name}`, 'success');
      } else {
        await api.createHost(payload);
        onNotify(`已添加主机 ${payload.name}`, 'success');
      }
      onSaved();
      onClose();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : '保存失败', 'error');
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-3 backdrop-blur-sm sm:p-4">
      <div className="flex max-h-[92dvh] w-full max-w-xl flex-col rounded-2xl border border-line-strong bg-elev shadow-2xl">
        <div className="flex items-center justify-between gap-2 border-b border-line px-4 py-3 sm:px-5 sm:py-4">
          <h2 className="min-w-0 truncate text-base font-semibold text-fg">
            {isEdit ? `编辑主机 · ${host.name}` : '新增 SSH 主机'}
          </h2>
          <button
            onClick={onClose}
            title="关闭"
            className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg p-2 text-dim transition hover:bg-hover hover:text-fg sm:h-auto sm:w-auto sm:p-1"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="min-h-0 flex-1 space-y-4 overflow-y-auto p-3 text-xs sm:p-5">
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label className="mb-1 block text-dim">主机名称 *</label>
              <input
                type="text"
                required
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="例如：prod-web-01"
                className={inputCls}
              />
            </div>
            <div>
              <label className="mb-1 block text-dim">所属分组</label>
              <input
                type="text"
                list="host-groups-datalist"
                value={groupName}
                onChange={(e) => setGroupName(e.target.value)}
                placeholder="默认分组"
                className={inputCls}
              />
              <datalist id="host-groups-datalist">
                {existingGroups.map((g) => (
                  <option key={g} value={g} />
                ))}
              </datalist>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-3 sm:grid-cols-12">
            <div className="col-span-2 sm:col-span-6">
              <label className="mb-1 block text-dim">主机地址 / IP *</label>
              <input
                type="text"
                required
                value={hostname}
                onChange={(e) => setHostname(e.target.value)}
                placeholder="192.168.1.10 或 example.com"
                className={`${inputCls} font-mono`}
              />
            </div>
            <div className="col-span-1 sm:col-span-3">
              <label className="mb-1 block text-dim">端口 *</label>
              <input
                type="number"
                required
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
                placeholder="root"
                className={`${inputCls} font-mono`}
              />
            </div>
          </div>

          {/* Auth type switcher */}
          <div>
            <label className="mb-1.5 block text-dim">认证方式</label>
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
                密码认证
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
                SSH 私钥认证
              </button>
            </div>
          </div>

          {authType === 'password' ? (
            <div>
              <label className="mb-1 block text-dim">
                SSH 密码 {isEdit && host?.has_password ? '（留空则不改原密码）' : '*'}
              </label>
              <input
                type="password"
                required={!isEdit || !host?.has_password}
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder={isEdit && host?.has_password ? '••••••••（已加密保存）' : '输入 SSH 登录密码'}
                className={inputCls}
              />
            </div>
          ) : (
            <div className="space-y-3">
              <div>
                <div className="mb-1 flex flex-wrap items-center justify-between gap-x-2 gap-y-1">
                  <label className="text-dim">
                    私钥内容 PEM / OpenSSH{' '}
                    {isEdit && host?.has_private_key ? '（留空则不改原私钥）' : '*'}
                  </label>
                  <label className="shrink-0 cursor-pointer text-accent hover:text-accent-hover">
                    <Upload className="mr-1 inline h-3 w-3" />
                    从文件导入
                    <input type="file" className="hidden" onChange={handleKeyFile} />
                  </label>
                </div>
                <textarea
                  rows={5}
                  required={!isEdit || !host?.has_private_key}
                  value={privateKey}
                  onChange={(e) => setPrivateKey(e.target.value)}
                  placeholder={
                    isEdit && host?.has_private_key
                      ? '私钥已加密保存（要换就粘贴新的）'
                      : '-----BEGIN OPENSSH PRIVATE KEY-----\n...'
                  }
                  className={`${inputCls} p-2.5 font-mono text-[11px]`}
                />
              </div>
              <div>
                <label className="mb-1 block text-dim">私钥口令（可选）</label>
                <input
                  type="password"
                  value={passphrase}
                  onChange={(e) => setPassphrase(e.target.value)}
                  placeholder={isEdit && host?.has_passphrase ? '口令已保存（留空不改）' : '若私钥无口令请留空'}
                  className={inputCls}
                />
              </div>
            </div>
          )}

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label className="mb-1 block text-dim">标签（逗号分隔）</label>
              <input
                type="text"
                value={tagsText}
                onChange={(e) => setTagsText(e.target.value)}
                placeholder="prod, k8s, tokyo"
                className={inputCls}
              />
            </div>
            <div>
              <label className="mb-1 block text-dim">备注</label>
              <input
                type="text"
                value={notes}
                onChange={(e) => setNotes(e.target.value)}
                placeholder="用途或备注"
                className={inputCls}
              />
            </div>
          </div>

          {probeMsg && (
            <div className="rounded-lg border border-line bg-bg px-3 py-2 font-mono text-[11px] text-accent">
              {probeMsg}
            </div>
          )}

          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line pt-4">
            <button
              type="button"
              onClick={handleTestTcp}
              disabled={probing || !hostname.trim()}
              className="flex items-center gap-1.5 rounded-lg border border-line px-3 py-2 text-dim transition hover:bg-hover hover:text-fg disabled:opacity-40"
            >
              <Activity className="h-3.5 w-3.5 text-ok" />
              {probing ? '探测中...' : 'TCP 连通测试'}
            </button>

            <div className="ml-auto flex items-center gap-2">
              <button
                type="button"
                onClick={onClose}
                className="rounded-lg border border-line px-4 py-2 text-dim transition hover:bg-hover hover:text-fg"
              >
                取消
              </button>
              <button
                type="submit"
                disabled={saving}
                className="rounded-lg bg-accent px-5 py-2 font-medium text-white transition hover:bg-accent-hover disabled:opacity-50"
              >
                {saving ? '保存中...' : isEdit ? '保存修改' : '添加主机'}
              </button>
            </div>
          </div>
        </form>
      </div>
    </div>
  );
}
