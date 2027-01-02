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
  /** Ask the Rune app to handle a system back press; 1 when consumed, 0 to let the system background the app. */
  backPressed(): number;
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
  /** Register ArkTS host services object (`openUrl`, `clipboard*`, `presentFileDialog`). */
  setHostServices(services: object): void;
  /** Deliver async file/photo picker completion JSON to Rust. */
  completeFileDialog(id: number, resultJson: string): void;
  /** Complete a pending device request (scan, camera capture). */
  completeDevice(id: number, resultJson: string): void;
  /** Deliver incoming `want.uri` deep link URL to Rust; returns 0 when accepted. */
  deliverOpenUrl(uri: string): number;
  /** Notify Rust of external system clipboard changes (bumps revision counter). */
  notifyClipboardChanged(): void;
  /** Deliver notification permission prompt result to `rune-notify`. */
  completeNotificationPermission(enabled: boolean): void;
  /** Deliver microphone permission prompt result to Rust host bridge. */
  completeMicrophonePermission(enabled: boolean): void;
  /** Deliver general runtime permission prompt result to `rune-core` permission bridge. */
  completeOhosRuntimePermission(kind: number, requestId: number, granted: boolean): void;
  /** Deliver notification `WantAgent` tap payload JSON to `rune-notify`. */
  deliverNotificationClick(json: string): void;
}

declare const runeNapi: RuneNapiModule;
export default runeNapi;
