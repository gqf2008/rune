/**
 * Type declarations for `libentry.so` (NAPI module `nm_modname = "entry"`).
 * DevEco resolves `import runeNapi from 'libentry.so'` to this file via the
 * sibling `oh-package.json5`.
 */
export interface RuneNapiModule {
  /** Initialize Rust runtime once; returns 0 on success. */
  start(): number;
  /** Set display density (physical px per logical point). */
  setDensity(density: number): void;
  /** Pause native vsync frame callbacks. */
  onBackground(): void;
  /** Resume native vsync frame callbacks. */
  onForeground(): void;
  /** Commit UTF-8 IME text to Rust. */
  sendImeText(text: string): void;
  /** Set/clear UTF-8 IME composing string in Rust. */
  setImeComposing(text: string): void;
  /** Delete `before` / `after` characters around the cursor. */
  deleteSurrounding(before: number, after: number): void;
  /** Register sandbox dirs (preferencesDir, filesDir, cacheDir) before start. */
  setAppDirs(configDir: string, dataDir: string, cacheDir: string): void;
  /** Finish the active IME composition preview. */
  finishIme(): void;
  /** Cancel/discard the active IME composition preview. */
  cancelIme(): void;
  /** Report XComponent surface screen origin in logical points (vp). */
  setSurfaceOrigin(xVp: number, yVp: number): void;
  /** Set bottom software-keyboard overlap in logical points for caret auto-reveal. */
  setKeyboardInset(pointsVp: number): void;
  /** Subscribe to app-driven status-bar background/content hex changes. */
  setSystemBarColorCallback(cb: ((bg: string, content: string) => void) | null): void;
  /** Report OS dark mode so Rune themes follow system appearance. */
  setDarkMode(dark: boolean): void;
  /** Fallback ArkTS touch forwarding (logical coordinates). */
  dispatchTouch(action: number, pointerId: number, x: number, y: number): void;
  /** Bind FrameNode surface lifecycle via OH_ArkUI_SurfaceHolder. */
  bindSurface(nodeContent: object): void;
  /** Unbind FrameNode surface lifecycle. */
  unbindSurface(): void;
}

declare const runeNapi: RuneNapiModule;
export default runeNapi;
