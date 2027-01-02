import runeNapi from 'libentry.so';

/**
 * Typed, fallback-safe wrapper around the NAPI module built from
 * `entry/src/main/cpp/napi_init.cpp` (`libentry.so`, module name `"entry"`).
 *
 * Every method guards against a missing native symbol or a native load failure
 * so ArkUI pages never crash if the native library is not packaged correctly.
 *
 * Lifecycle contract with the Rust cdylib (which must export the `rune_ohos_*`
 * C ABI symbols and be linked into or loaded alongside `libentry.so`):
 * - `setDensity` should be called before (or as soon as) the surface is created.
 * - `start()` initializes Rust once; surface create/change/destroy and vsync
 *   frames are driven natively by the XComponent and OH_NativeVSync callbacks.
 * - `onBackground()` / `onForeground()` pause and resume the vsync frame loop.
 */
export class NativeBridge {
  private static available: boolean | undefined = undefined;

  private static isReady(): boolean {
    if (NativeBridge.available === undefined) {
      NativeBridge.available = runeNapi !== null && runeNapi !== undefined;
    }
    return NativeBridge.available;
  }

  /** Initialize the Rust side once. Returns 0 on success (or if already started). */
  static start(): number {
    if (!NativeBridge.isReady()) {
      return -1;
    }
    try {
      return runeNapi.start();
    } catch (err) {
      console.error(`[NativeBridge] start failed: ${JSON.stringify(err)}`);
      return -2;
    }
  }

  /** Report display density (physical px per logical point / vp). */
  static setDensity(density: number): void {
    if (!NativeBridge.isReady() || !(density > 0)) {
      return;
    }
    try {
      runeNapi.setDensity(density);
    } catch (err) {
      console.error(`[NativeBridge] setDensity failed: ${JSON.stringify(err)}`);
    }
  }

  /** Pause native vsync-driven rendering (call from background / inactive). */
  static onBackground(): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.onBackground();
    } catch (err) {
      console.error(`[NativeBridge] onBackground failed: ${JSON.stringify(err)}`);
    }
  }

  /** Resume native vsync-driven rendering (call from foreground / active). */
  static onForeground(): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.onForeground();
    } catch (err) {
      console.error(`[NativeBridge] onForeground failed: ${JSON.stringify(err)}`);
    }
  }

  /**
   * Ask the running Rune app to handle a system back press (pop a page, close a
   * chat or overlay). Returns true when the app consumed it; false lets the
   * system background the app.
   */
  static backPressed(): boolean {
    if (!NativeBridge.isReady()) {
      return false;
    }
    try {
      return runeNapi.backPressed() === 1;
    } catch (err) {
      console.error(`[NativeBridge] backPressed failed: ${JSON.stringify(err)}`);
      return false;
    }
  }

  /** Commit composed IME text (UTF-8 string) to Rust. */
  static sendImeText(text: string): void {
    if (!NativeBridge.isReady() || text.length === 0) {
      return;
    }
    try {
      runeNapi.sendImeText(text);
    } catch (err) {
      console.error(`[NativeBridge] sendImeText failed: ${JSON.stringify(err)}`);
    }
  }

  /** Update the current IME composition string (empty string clears it). */
  static setImeComposing(text: string): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.setImeComposing(text);
    } catch (err) {
      console.error(`[NativeBridge] setImeComposing failed: ${JSON.stringify(err)}`);
    }
  }

  /** Delete `before` characters before and `after` characters after the cursor. */
  static deleteSurrounding(before: number, after: number): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.deleteSurrounding(Math.max(0, Math.trunc(before)), Math.max(0, Math.trunc(after)));
    } catch (err) {
      console.error(`[NativeBridge] deleteSurrounding failed: ${JSON.stringify(err)}`);
    }
  }

  /** Register sandbox directories before `start()` so prefs and files land in app storage. */
  static setAppDirs(configDir: string, dataDir: string, cacheDir: string): void {
    if (!NativeBridge.isReady() || configDir.length === 0 || dataDir.length === 0 || cacheDir.length === 0) {
      return;
    }
    try {
      runeNapi.setAppDirs(configDir, dataDir, cacheDir);
    } catch (err) {
      console.error(`[NativeBridge] setAppDirs failed: ${JSON.stringify(err)}`);
    }
  }

  /** Commit the active composition preview without inserting extra text. */
  static finishIme(): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.finishIme();
    } catch (err) {
      console.error(`[NativeBridge] finishIme failed: ${JSON.stringify(err)}`);
    }
  }

  /** Discard the active composition preview (focus loss / session cancel). */
  static cancelIme(): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.cancelIme();
    } catch (err) {
      console.error(`[NativeBridge] cancelIme failed: ${JSON.stringify(err)}`);
    }
  }

  /**
   * Forward an ArkTS `onTouch` event in logical coordinates (vp / points).
   *
   * Native `DispatchTouchEvent` on `OH_NativeXComponent` is the primary touch
   * path. The C++ bridge ignores ArkTS-forwarded touches once native touch
   * delivery has been observed, so calling this never double-delivers touches.
   *
   * @param action 0=DOWN, 1=UP, 2=MOVE, 3=CANCEL
   * @param pointerId finger identifier
   * @param x logical x relative to the XComponent (vp)
   * @param y logical y relative to the XComponent (vp)
   */
  static dispatchTouch(action: number, pointerId: number, x: number, y: number): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.dispatchTouch(action, pointerId, x, y);
    } catch (err) {
      console.error(`[NativeBridge] dispatchTouch failed: ${JSON.stringify(err)}`);
    }
  }

  /** Bind XComponent FrameNode surface lifecycle via OH_ArkUI_SurfaceHolder. */
  static bindSurface(nodeContent: object): number {
    if (!NativeBridge.isReady()) {
      return -1;
    }
    try {
      runeNapi.bindSurface(nodeContent);
      return 0;
    } catch (err) {
      console.error(`[NativeBridge] bindSurface failed: ${JSON.stringify(err)}`);
      return -2;
    }
  }

  /** Unbind XComponent FrameNode surface lifecycle. */
  static unbindSurface(): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.unbindSurface();
    } catch (err) {
      console.error(`[NativeBridge] unbindSurface failed: ${JSON.stringify(err)}`);
    }
  }

  /** Report XComponent surface screen origin in logical points (vp) for IME cursor placement. */
  static setSurfaceOrigin(xVp: number, yVp: number): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.setSurfaceOrigin(xVp, yVp);
    } catch (err) {
      console.error(`[NativeBridge] setSurfaceOrigin failed: ${JSON.stringify(err)}`);
    }
  }

  /** Report software keyboard bottom overlap in logical points for caret auto-reveal. */
  static setKeyboardInset(pointsVp: number): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.setKeyboardInset(pointsVp);
    } catch (err) {
      console.error(`[NativeBridge] setKeyboardInset failed: ${JSON.stringify(err)}`);
    }
  }

  /** Report OS dark mode from context.config.colorMode so Rune themes match the system. */
  static setDarkMode(dark: boolean): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.setDarkMode(dark);
    } catch (err) {
      console.error(`[NativeBridge] setDarkMode failed: ${JSON.stringify(err)}`);
    }
  }

  /**
   * Register an ArkTS callback for app-driven status-bar color changes. The native
   * bridge invokes it once with the current style and again whenever Rune's UI
   * theme changes, passing `(bgHex, contentHex)` such as `("#313338", "#F2F3F5")`.
   * Pass `null` to detach. Apps without the optional C export never trigger it.
   */
  static setSystemBarColorCallback(cb: ((bg: string, content: string) => void) | null): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.setSystemBarColorCallback(cb);
    } catch (err) {
      console.error(`[NativeBridge] setSystemBarColorCallback failed: ${JSON.stringify(err)}`);
    }
  }

  /** Register the ArkTS `HostServices` instance handling URLs, clipboard and file pickers. */
  static setHostServices(services: object): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.setHostServices(services);
    } catch (err) {
      console.error(`[NativeBridge] setHostServices failed: ${JSON.stringify(err)}`);
    }
  }

  /** Complete a pending file/photo dialog by its request id. */
  static completeFileDialog(id: number, resultJson: string): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.completeFileDialog(id, resultJson);
    } catch (err) {
      console.error(`[NativeBridge] completeFileDialog failed: ${JSON.stringify(err)}`);
    }
  }

  /** Complete a pending device request (scan, camera capture) by its request id. */
  static completeDevice(id: number, resultJson: string): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.completeDevice(id, resultJson);
    } catch (err) {
      console.error(`[NativeBridge] completeDevice failed: ${JSON.stringify(err)}`);
    }
  }

  /** Deliver a deep-link `want.uri` to Rust `App::on_open_url`; returns 0 when accepted. */
  static deliverOpenUrl(uri: string): number {
    if (!NativeBridge.isReady() || uri.length === 0) {
      return -1;
    }
    try {
      return runeNapi.deliverOpenUrl(uri);
    } catch (err) {
      console.error(`[NativeBridge] deliverOpenUrl failed: ${JSON.stringify(err)}`);
      return -2;
    }
  }

  /** Notify Rust that external clipboard contents changed. */
  static notifyClipboardChanged(): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.notifyClipboardChanged();
    } catch (err) {
      console.error(`[NativeBridge] notifyClipboardChanged failed: ${JSON.stringify(err)}`);
    }
  }
  /** Deliver notification permission prompt result to `rune-notify`. */
  static completeNotificationPermission(enabled: boolean): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.completeNotificationPermission(enabled);
    } catch (err) {
      console.error(`[NativeBridge] completeNotificationPermission failed: ${JSON.stringify(err)}`);
    }
  }

  /** Deliver notification tap payload JSON to `rune-notify`. */
  static deliverNotificationClick(json: string): void {
    if (!NativeBridge.isReady() || json.length === 0) {
      return;
    }
    try {
      runeNapi.deliverNotificationClick(json);
    } catch (err) {
      console.error(`[NativeBridge] deliverNotificationClick failed: ${JSON.stringify(err)}`);
    }
  }
  /** Deliver microphone runtime permission prompt result to Rust. */
  static completeMicrophonePermission(enabled: boolean): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.completeMicrophonePermission(enabled);
    } catch (err) {
      console.error(`[NativeBridge] completeMicrophonePermission failed: ${JSON.stringify(err)}`);
    }
  }

  /** Deliver general runtime permission prompt result to Rust. */
  static completeOhosRuntimePermission(kind: number, requestId: number, granted: boolean): void {
    if (!NativeBridge.isReady()) {
      return;
    }
    try {
      runeNapi.completeOhosRuntimePermission(kind, requestId, granted);
    } catch (err) {
      console.error(`[NativeBridge] completeOhosRuntimePermission failed: ${JSON.stringify(err)}`);
    }
  }
}

