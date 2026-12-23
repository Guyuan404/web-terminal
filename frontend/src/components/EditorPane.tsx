import { useEffect, useRef, useState } from 'react';
import { basicSetup } from 'codemirror';
import { Compartment, EditorState, type Extension } from '@codemirror/state';
import { EditorView, keymap } from '@codemirror/view';
import { defaultKeymap, historyKeymap, indentWithTab } from '@codemirror/commands';
import { searchKeymap, highlightSelectionMatches } from '@codemirror/search';
import { StreamLanguage } from '@codemirror/language';
import { javascript } from '@codemirror/lang-javascript';
import { python } from '@codemirror/lang-python';
import { html } from '@codemirror/lang-html';
import { css } from '@codemirror/lang-css';
import { json } from '@codemirror/lang-json';
import { yaml } from '@codemirror/lang-yaml';
import { xml } from '@codemirror/lang-xml';
import { sql } from '@codemirror/lang-sql';
import { rust } from '@codemirror/lang-rust';
import { go } from '@codemirror/lang-go';
import { cpp } from '@codemirror/lang-cpp';
import { java } from '@codemirror/lang-java';
import { markdown } from '@codemirror/lang-markdown';
import { shell } from '@codemirror/legacy-modes/mode/shell';
import { nginx } from '@codemirror/legacy-modes/mode/nginx';
import { dockerFile } from '@codemirror/legacy-modes/mode/dockerfile';
import { toml } from '@codemirror/legacy-modes/mode/toml';
import { properties } from '@codemirror/legacy-modes/mode/properties';
import { Check, Copy, FileCode2, Save, ShieldAlert, X } from 'lucide-react';
import type { EditorTab } from '../types';

interface Props {
  tab: EditorTab;
  themeId: string;
  isActive: boolean;
  onChange: (tabId: string, content: string) => void;
  onSave: (tabId: string) => void;
  onClose: (tabId: string) => void;
  onNotify: (msg: string, tone?: 'success' | 'error') => void;
}

function langForFile(name: string): Extension {
  const base = name.toLowerCase().split('/').pop() ?? name.toLowerCase();
  const ext = base.includes('.') ? base.slice(base.lastIndexOf('.') + 1) : '';

  if (base === 'dockerfile' || base.startsWith('dockerfile.') || base.endsWith('.dockerfile')) {
    return StreamLanguage.define(dockerFile);
  }
  if (base === 'nginx.conf' || base.startsWith('nginx') || base.endsWith('.nginx')) {
    return StreamLanguage.define(nginx);
  }
  if (base === 'makefile' || base === 'cmakelists.txt') {
    return StreamLanguage.define(shell);
  }

  switch (ext) {
    case 'sh':
    case 'bash':
    case 'zsh':
    case 'ksh':
    case 'fish':
      return StreamLanguage.define(shell);
    case 'conf':
      return base.includes('nginx') ? StreamLanguage.define(nginx) : StreamLanguage.define(properties);
    case 'ini':
    case 'cfg':
    case 'properties':
    case 'env':
    case 'service':
    case 'socket':
    case 'timer':
    case 'mount':
    case 'desktop':
      return StreamLanguage.define(properties);
    case 'toml':
      return StreamLanguage.define(toml);
    case 'yml':
    case 'yaml':
      return yaml();
    case 'json':
    case 'jsonc':
      return json();
    case 'js':
    case 'jsx':
      return javascript({ jsx: true });
    case 'ts':
      return javascript({ typescript: true });
    case 'tsx':
      return javascript({ jsx: true, typescript: true });
    case 'mjs':
    case 'cjs':
      return javascript();
    case 'py':
    case 'pyw':
      return python();
    case 'html':
    case 'htm':
    case 'vue':
    case 'svelte':
      return html({ matchClosingTags: true });
    case 'css':
    case 'scss':
    case 'less':
      return css();
    case 'xml':
    case 'svg':
    case 'plist':
      return xml();
    case 'sql':
      return sql();
    case 'rs':
      return rust();
    case 'go':
      return go();
    case 'c':
    case 'h':
    case 'cc':
    case 'cpp':
    case 'cxx':
    case 'hpp':
    case 'hh':
      return cpp();
    case 'java':
      return java();
    case 'md':
    case 'markdown':
      return markdown();
    default:
      return [];
  }
}

function editorTheme(): Extension {
  return EditorView.theme({
    '&': {
      height: '100%',
      backgroundColor: 'var(--bg-elev)',
      color: 'var(--text)',
      fontSize: '13px',
    },
    '.cm-scroller': {
      fontFamily: 'var(--mono)',
      lineHeight: '1.6',
    },
    '.cm-content': {
      caretColor: 'var(--accent)',
      padding: '8px 0',
    },
    '.cm-cursor, .cm-dropCursor': {
      borderLeftColor: 'var(--accent)',
      borderLeftWidth: '2px',
    },
    '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection':
      {
        backgroundColor: 'var(--selection)',
      },
    '.cm-gutters': {
      backgroundColor: 'var(--bg-elev)',
      color: 'var(--text-faint)',
      border: 'none',
      borderRight: '1px solid var(--border)',
    },
    '.cm-activeLineGutter': {
      backgroundColor: 'var(--accent-soft)',
      color: 'var(--text-dim)',
    },
    '.cm-activeLine': {
      backgroundColor: 'var(--accent-soft)',
    },
    '.cm-selectionMatch': {
      backgroundColor: 'var(--accent-2-soft)',
    },
    '.cm-searchMatch': {
      backgroundColor: 'var(--accent-2-soft)',
      outline: '1px solid var(--accent-ring)',
    },
    '.cm-searchMatch.cm-searchMatch-selected': {
      backgroundColor: 'var(--selection)',
    },
    '.cm-panels': {
      backgroundColor: 'var(--bg-elev-2)',
      color: 'var(--text)',
      borderColor: 'var(--border)',
    },
    '.cm-panels.cm-panels-top': {
      borderBottom: '1px solid var(--border-strong)',
    },
    '.cm-panel input, .cm-panel button, .cm-panel select': {
      backgroundColor: 'var(--bg-elev)',
      color: 'var(--text)',
      border: '1px solid var(--border-strong)',
      borderRadius: '4px',
      padding: '2px 6px',
      fontSize: '12px',
    },
    '.cm-panel button': {
      cursor: 'pointer',
    },
    '.cm-panel label': {
      color: 'var(--text-dim)',
      fontSize: '12px',
    },
    '.cm-tooltip': {
      backgroundColor: 'var(--bg-elev-2)',
      color: 'var(--text)',
      border: '1px solid var(--border-strong)',
    },
    '.cm-matchingBracket, &.cm-focused .cm-matchingBracket': {
      backgroundColor: 'var(--accent-2-soft)',
      outline: '1px solid var(--accent-ring)',
    },
    '.cm-foldPlaceholder': {
      backgroundColor: 'var(--bg-elev-2)',
      border: '1px solid var(--border)',
      color: 'var(--text-dim)',
    },
  });
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

function formatMode(mode: string): string {
  const m = (mode || '').trim();
  if (/^[0-7]{3,4}$/.test(m)) return m.padStart(4, '0');
  return m || '----';
}

export function EditorPane({ tab, themeId, isActive, onChange, onSave, onClose, onNotify }: Props) {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const viewRef = useRef<EditorView | null>(null);
  const [themeComp] = useState(() => new Compartment());
  const [langComp] = useState(() => new Compartment());
  const [roComp] = useState(() => new Compartment());
  const [cursor, setCursor] = useState({ line: 1, col: 1, lines: 1 });
  const [copied, setCopied] = useState(false);

  const callbacksRef = useRef({ onChange, onSave });
  callbacksRef.current = { onChange, onSave };

  // Mount editor once per tab
  useEffect(() => {
    const el = hostRef.current;
    if (!el) return;

    const state = EditorState.create({
      doc: tab.content,
      extensions: [
        basicSetup,
        langComp.of(langForFile(tab.name)),
        themeComp.of(editorTheme()),
        roComp.of(EditorView.editable.of(!tab.readOnly)),
        keymap.of([
          {
            key: 'Mod-s',
            preventDefault: true,
            run: () => {
              callbacksRef.current.onSave(tab.tabId);
              return true;
            },
          },
          indentWithTab,
          ...defaultKeymap,
          ...historyKeymap,
          ...searchKeymap,
        ]),
        highlightSelectionMatches(),
        EditorView.contentAttributes.of({ spellcheck: 'false', autocapitalize: 'off' }),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            callbacksRef.current.onChange(tab.tabId, update.state.doc.toString());
          }
          if (update.docChanged || update.selectionSet) {
            const sel = update.state.selection.main;
            const line = update.state.doc.lineAt(sel.head);
            setCursor({
              line: line.number,
              col: sel.head - line.from + 1,
              lines: update.state.doc.lines,
            });
          }
        }),
      ],
    });

    const view = new EditorView({ state, parent: el });
    viewRef.current = view;
    setCursor({ line: 1, col: 1, lines: state.doc.lines });

    return () => {
      view.destroy();
      viewRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Reconfigure theme on UI theme change
  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    view.dispatch({ effects: themeComp.reconfigure(editorTheme()) });
  }, [themeId, themeComp]);

  // Reconfigure read-only state
  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    view.dispatch({ effects: roComp.reconfigure(EditorView.editable.of(!tab.readOnly)) });
  }, [tab.readOnly, roComp]);

  // Reflect externally replaced content (e.g. conflict reload)
  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const current = view.state.doc.toString();
    if (current !== tab.content) {
      view.dispatch({
        changes: { from: 0, to: current.length, insert: tab.content },
      });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tab.content]);

  // Focus when tab becomes active
  useEffect(() => {
    if (!isActive) return;
    const timer = window.setTimeout(() => viewRef.current?.focus(), 30);
    return () => window.clearTimeout(timer);
  }, [isActive]);

  useEffect(() => {
    if (!isActive) return;
    viewRef.current?.requestMeasure();
  }, [isActive]);

  const dirty = tab.content !== tab.savedContent;

  const copyPath = async () => {
    try {
      await navigator.clipboard.writeText(tab.path);
      setCopied(true);
      onNotify('路径已复制', 'success');
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      onNotify('复制失败', 'error');
    }
  };

  return (
    <div className={isActive ? 'flex h-full flex-1 flex-col min-h-0 bg-bg' : 'hidden'}>
      {/* Editor toolbar */}
      <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line bg-elev px-2 py-2 text-xs sm:gap-3 sm:px-3">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <FileCode2 className="h-4 w-4 shrink-0 text-accent" />
          <div className="min-w-0">
            <div className="flex items-center gap-1.5">
              <span className="truncate font-semibold text-fg">{tab.name}</span>
              {dirty && (
                <span
                  title="未保存的修改"
                  className="h-1.5 w-1.5 shrink-0 rounded-full bg-warn"
                />
              )}
              {tab.readOnly && (
                <span className="shrink-0 rounded bg-warn-soft px-1.5 py-0.5 text-[10px] font-medium text-warn">
                  只读
                </span>
              )}
              {tab.saving && (
                <span className="shrink-0 animate-pulse text-[10px] text-accent">保存中...</span>
              )}
            </div>
            <div className="mt-0.5 flex min-w-0 items-center gap-1.5">
              <span
                className="truncate font-mono text-[11px] text-faint select-all"
                title={tab.path}
              >
                {tab.path}
              </span>
              <button
                onClick={copyPath}
                title="复制完整径径"
                className="shrink-0 rounded p-1 text-faint transition hover:bg-hover hover:text-fg sm:p-0.5"
              >
                {copied ? <Check className="h-3 w-3 text-ok" /> : <Copy className="h-3 w-3" />}
              </button>
            </div>
          </div>
        </div>

        <div className="ml-auto flex shrink-0 items-center gap-1.5 sm:gap-2">
          <div className="hidden items-center gap-1.5 font-mono text-[11px] text-faint md:flex">
            <span className="rounded border border-line bg-elev2 px-1.5 py-0.5">
              {formatMode(tab.mode)}
            </span>
            <span className="rounded border border-line bg-elev2 px-1.5 py-0.5">
              {tab.encoding || 'utf-8'}
            </span>
            <span className="rounded border border-line bg-elev2 px-1.5 py-0.5">
              {formatBytes(tab.size)}
            </span>
          </div>
          <button
            onClick={() => onSave(tab.tabId)}
            disabled={tab.saving || tab.readOnly}
            title="保存 (Ctrl+S)"
            className={`flex min-h-8 items-center gap-1.5 rounded-md px-2.5 py-1.5 text-xs font-medium transition disabled:cursor-not-allowed disabled:opacity-40 sm:min-h-0 ${
              dirty
                ? 'bg-accent text-white hover:bg-accent-hover'
                : 'border border-line bg-elev2 text-dim hover:text-fg'
            }`}
          >
            <Save className="h-3.5 w-3.5" />
            {tab.saving ? '保存中...' : '保存'}
          </button>
          <button
            onClick={() => onClose(tab.tabId)}
            title="关闭编辑器标签"
            className="flex h-8 w-8 items-center justify-center rounded-md border border-line bg-elev2 p-1.5 text-dim transition hover:border-danger/40 hover:text-danger sm:h-auto sm:w-auto"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {tab.error && (
        <div className="flex shrink-0 items-center gap-2 border-b border-danger/30 bg-danger/10 px-3 py-2 text-xs text-danger">
          <ShieldAlert className="h-4 w-4 shrink-0" />
          <span className="break-all">{tab.error}</span>
        </div>
      )}

      {/* CodeMirror host */}
      <div className="relative min-h-0 flex-1 overflow-hidden">
        <div ref={hostRef} className="h-full w-full" />
      </div>

      {/* Status bar */}
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-x-3 gap-y-0.5 border-t border-line bg-elev px-2 py-1 font-mono text-[11px] text-faint sm:px-3">
        <div className="flex items-center gap-2 sm:gap-3">
          <span>
            行 {cursor.line}, 列 {cursor.col}
          </span>
          <span className="hidden sm:inline">共 {cursor.lines} 行</span>
          <span className="hidden sm:inline">{tab.encoding || 'utf-8'}</span>
        </div>
        <div className="flex items-center gap-2 sm:gap-3">
          <span className="hidden sm:inline">权限 {formatMode(tab.mode)}</span>
          <span>{dirty ? '● 未保存' : '已保存'}</span>
        </div>
      </div>
    </div>
  );
}
