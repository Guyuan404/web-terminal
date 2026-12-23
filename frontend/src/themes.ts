import type { ITheme } from '@xterm/xterm';

export interface UiTheme {
  id: string;
  label: string;
  swatches: string[];
  terminal: ITheme;
}

export const UI_THEMES: UiTheme[] = [
  {
    id: 'mono-contrast',
    label: 'Mono Contrast',
    swatches: ['#000000', '#ffffff', '#000000', '#ffffff'],
    terminal: {
      background: '#000000',
      foreground: '#ffffff',
      cursor: '#ffffff',
      cursorAccent: '#000000',
      selectionBackground: 'rgba(255, 255, 255, 0.3)',
      black: '#3d3d3d',
      red: '#bdbdbd',
      green: '#d6d6d6',
      yellow: '#ececec',
      blue: '#a6a6a6',
      magenta: '#c9c9c9',
      cyan: '#e3e3e3',
      white: '#ffffff',
      brightBlack: '#737373',
      brightRed: '#d8d8d8',
      brightGreen: '#e8e8e8',
      brightYellow: '#ffffff',
      brightBlue: '#c2c2c2',
      brightMagenta: '#dcdcdc',
      brightCyan: '#f2f2f2',
      brightWhite: '#ffffff',
    },
  },
  {
    id: 'desert-rose',
    label: 'Desert Rose',
    swatches: ['#5d2e46', '#b87d6d', '#d4a5a5', '#e8d5c4'],
    terminal: {
      background: '#21121b',
      foreground: '#f2e5df',
      cursor: '#d4a5a5',
      cursorAccent: '#21121b',
      selectionBackground: 'rgba(122, 58, 88, 0.55)',
      black: '#3a2130',
      red: '#d17a86',
      green: '#8fbf9f',
      yellow: '#e0b98a',
      blue: '#8fa7d6',
      magenta: '#c99ac0',
      cyan: '#9fc7c4',
      white: '#e8d5c4',
      brightBlack: '#6e5061',
      brightRed: '#f29aa5',
      brightGreen: '#a9d9b8',
      brightYellow: '#f2d1a3',
      brightBlue: '#a8bde8',
      brightMagenta: '#e0b3d6',
      brightCyan: '#b9e0dd',
      brightWhite: '#fff6f1',
    },
  },
  {
    id: 'ocean-depths',
    label: 'Ocean Depths',
    swatches: ['#1a2332', '#2d8b8b', '#a8dadc', '#f1faee'],
    terminal: {
      background: '#0b1119',
      foreground: '#d7e3ea',
      cursor: '#a8dadc',
      cursorAccent: '#0b1119',
      selectionBackground: 'rgba(45, 139, 139, 0.38)',
      black: '#1a2332',
      red: '#e07a7a',
      green: '#7fd1b0',
      yellow: '#e6d08a',
      blue: '#6fb1d6',
      magenta: '#b39ddb',
      cyan: '#a8dadc',
      white: '#d7e3ea',
      brightBlack: '#4a5c6e',
      brightRed: '#f29595',
      brightGreen: '#9be3c6',
      brightYellow: '#f2e0a6',
      brightBlue: '#8fc6e6',
      brightMagenta: '#cbb8e8',
      brightCyan: '#c4e8ea',
      brightWhite: '#f1faee',
    },
  },
  {
    id: 'modern-minimalist',
    label: 'Modern Minimalist',
    swatches: ['#36454f', '#708090', '#d3d3d3', '#ffffff'],
    terminal: {
      background: '#1b232b',
      foreground: '#dde4ea',
      cursor: '#9fb4c7',
      cursorAccent: '#1b232b',
      selectionBackground: 'rgba(112, 128, 144, 0.42)',
      black: '#2a343d',
      red: '#d98b8b',
      green: '#8fc7a4',
      yellow: '#d9c48a',
      blue: '#8aa9c4',
      magenta: '#b9a5cf',
      cyan: '#94c6cf',
      white: '#dde4ea',
      brightBlack: '#56636f',
      brightRed: '#e8a3a3',
      brightGreen: '#a9d9ba',
      brightYellow: '#e8d7a5',
      brightBlue: '#a3bdd4',
      brightMagenta: '#cbbbe0',
      brightCyan: '#aed5dc',
      brightWhite: '#f5f8fa',
    },
  },
  {
    id: 'arctic-frost',
    label: 'Arctic Frost',
    swatches: ['#4a6fa5', '#d4e4f7', '#c0c0c0', '#fafafa'],
    terminal: {
      background: '#0f1a29',
      foreground: '#dbe7f5',
      cursor: '#a9c6e8',
      cursorAccent: '#0f1a29',
      selectionBackground: 'rgba(74, 111, 165, 0.48)',
      black: '#1c2c42',
      red: '#e08a92',
      green: '#8fcfb0',
      yellow: '#e6d39a',
      blue: '#8fb8e8',
      magenta: '#b9a8e0',
      cyan: '#a9d6e8',
      white: '#dbe7f5',
      brightBlack: '#4e6584',
      brightRed: '#f0a4ab',
      brightGreen: '#a9e0c4',
      brightYellow: '#f2e2b3',
      brightBlue: '#a9c9f0',
      brightMagenta: '#cdbfea',
      brightCyan: '#bfe3ef',
      brightWhite: '#f5faff',
    },
  },
];

export const DEFAULT_THEME_ID = 'mono-contrast';
const THEME_STORAGE_KEY = 'wt-theme';

export function isThemeId(id: unknown): id is string {
  return typeof id === 'string' && UI_THEMES.some((t) => t.id === id);
}

export function getStoredTheme(): string {
  try {
    const saved = localStorage.getItem(THEME_STORAGE_KEY);
    if (isThemeId(saved)) return saved;
  } catch {
    // ignore storage failures
  }
  return DEFAULT_THEME_ID;
}

export function applyTheme(themeId: string, persist = true): string {
  const next = isThemeId(themeId) ? themeId : DEFAULT_THEME_ID;
  document.body.dataset.theme = next;
  if (persist) {
    try {
      localStorage.setItem(THEME_STORAGE_KEY, next);
    } catch {
      // ignore storage failures
    }
  }
  return next;
}

export function bootstrapTheme(): void {
  applyTheme(getStoredTheme(), false);
}

/** 按 UI 主题 id 返回配套 xterm 配色 */
export function getTerminalTheme(themeId: string): ITheme {
  const preset = UI_THEMES.find((t) => t.id === themeId) ?? UI_THEMES[0];
  return preset.terminal;
}
