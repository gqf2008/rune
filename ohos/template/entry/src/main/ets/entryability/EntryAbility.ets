import { AbilityConstant, Configuration, ConfigurationConstant, UIAbility, Want } from '@kit.AbilityKit';
import { display, window } from '@kit.ArkUI';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { NativeBridge } from '../common/NativeBridge';
import { HostServices } from '../common/HostServices';

const DOMAIN: number = 0x5200;
const TAG: string = 'RuneEntryAbility';
export const KEY_APP_FOREGROUND: string = 'appForeground';

export default class EntryAbility extends UIAbility {
  private windowClass: window.Window | undefined = undefined;
  private lastAppBarBg: string | undefined = undefined;
  private lastAppBarContent: string = '#F2F3F5';
  private hostServices: HostServices | undefined = undefined;

  onCreate(want: Want, launchParam: AbilityConstant.LaunchParam): void {
    AppStorage.setOrCreate(KEY_APP_FOREGROUND, true);
    // Sandbox dirs must be registered before `start()` builds the App / Prefs / LayerHost.
    NativeBridge.setAppDirs(
      this.context.preferencesDir,
      this.context.filesDir,
      this.context.cacheDir,
    );
    // Warm up the native library and initialize Rust once (idempotent).
    NativeBridge.setDarkMode(this.context.config.colorMode === ConfigurationConstant.ColorMode.COLOR_MODE_DARK);
    NativeBridge.setDensity(this.readDensity());
    NativeBridge.start();
    const services = new HostServices(this.context);
    this.hostServices = services;
    NativeBridge.setHostServices(services);
    this.forwardWantUri(want);
    hilog.info(DOMAIN, TAG, 'onCreate');
  }

  onNewWant(want: Want, launchParam: AbilityConstant.LaunchParam): void {
    this.forwardWantUri(want);
    hilog.info(DOMAIN, TAG, `onNewWant reason=${launchParam.launchReason}`);
  }

  private forwardWantUri(want: Want): void {
    const params = want.parameters;
    if (params !== undefined) {
      const clickJson = params['runeNotifyClick'];
      if (typeof clickJson === 'string' && clickJson.length > 0) {
        NativeBridge.deliverNotificationClick(clickJson);
      }
      const notifyUrl = params['runeNotifyOpenUrl'];
      if (typeof notifyUrl === 'string' && notifyUrl.length > 0) {
        const nrc = NativeBridge.deliverOpenUrl(notifyUrl);
        hilog.info(DOMAIN, TAG, `forwardNotifyUrl rc=${nrc}`);
      }
    }
    const uri = want.uri;
    if (uri !== undefined && uri.length > 0) {
      const rc = NativeBridge.deliverOpenUrl(uri);
      hilog.info(DOMAIN, TAG, `forwardWantUri rc=${rc} len=${uri.length}`);
    }
  }

  onWindowStageCreate(windowStage: window.WindowStage): void {
    windowStage.loadContent('pages/Index', (err) => {
      if (err.code) {
        hilog.error(DOMAIN, TAG, `loadContent failed: ${JSON.stringify(err)}`);
        return;
      }
      if (this.windowClass !== undefined) {
        this.applyWindowChrome(this.windowClass);
      }
      hilog.info(DOMAIN, TAG, 'loaded pages/Index');
    });

    try {
      windowStage.getMainWindow().then((win: window.Window) => {
        this.windowClass = win;
        this.applyWindowChrome(win);
        win.on('avoidAreaChange', () => {
          this.updateAvoidArea(win);
        });
      }).catch((err: Object) => {
        hilog.warn(DOMAIN, TAG, `getMainWindow failed: ${JSON.stringify(err)}`);
      });
    } catch (err) {
      hilog.warn(DOMAIN, TAG, `window helper failed: ${JSON.stringify(err)}`);
    }
  }

  private applyWindowBg(win: window.Window): void {
    const isDark = this.context.config.colorMode === ConfigurationConstant.ColorMode.COLOR_MODE_DARK;
    const bg = this.lastAppBarBg !== undefined ? this.lastAppBarBg : (isDark ? '#121314' : '#F0F1F4');
    const content = this.lastAppBarBg !== undefined ? this.lastAppBarContent : (isDark ? '#F2F3F5' : '#232428');
    AppStorage.setOrCreate('appBarBgHex', bg);
    try {
      win.setWindowBackgroundColor(bg);
      win.setWindowSystemBarProperties({
        statusBarColor: bg,
        statusBarContentColor: content,
      }).catch((err: Object) => {
        hilog.warn(DOMAIN, TAG, `setWindowSystemBarProperties failed: ${JSON.stringify(err)}`);
      });
    } catch (err) {
      hilog.warn(DOMAIN, TAG, `setWindowBackgroundColor failed: ${JSON.stringify(err)}`);
    }
  }

  private applyWindowChrome(win: window.Window): void {
    const isDark = this.context.config.colorMode === ConfigurationConstant.ColorMode.COLOR_MODE_DARK;
    win.setWindowLayoutFullScreen(true).then(() => {
      // Keep the system status bar (clock/signal/battery) visible above the camera cutout;
      // hide navigation bars for content space. TYPE_SYSTEM top avoid-area then matches bar height.
      win.setSpecificSystemBarEnabled('status', true).catch((err: Object) => {
        hilog.warn(DOMAIN, TAG, `show status bar failed: ${JSON.stringify(err)}`);
      });
      win.setSpecificSystemBarEnabled('navigationIndicator', false).catch((err: Object) => {
        hilog.warn(DOMAIN, TAG, `hide nav indicator failed: ${JSON.stringify(err)}`);
      });
      win.setSpecificSystemBarEnabled('navigation', false).catch((err: Object) => {
        hilog.warn(DOMAIN, TAG, `hide navigation bar failed: ${JSON.stringify(err)}`);
      });
      this.updateAvoidArea(win);
    }).catch((err: Object) => {
      hilog.warn(DOMAIN, TAG, `setWindowLayoutFullScreen failed: ${JSON.stringify(err)}`);
    });
    this.applyWindowBg(win);
    NativeBridge.setSystemBarColorCallback((bg: string, content: string) => {
      this.lastAppBarBg = bg;
      this.lastAppBarContent = content;
      AppStorage.setOrCreate('appBarBgHex', bg);
      if (this.windowClass !== undefined) {
        const w = this.windowClass;
        try {
          w.setWindowBackgroundColor(bg);
          w.setWindowSystemBarProperties({
            statusBarColor: bg,
            statusBarContentColor: content,
          }).catch((err: Object) => {
            hilog.warn(DOMAIN, TAG, `live statusBarColor failed: ${JSON.stringify(err)}`);
          });
        } catch (err) {
          hilog.warn(DOMAIN, TAG, `live window bg failed: ${JSON.stringify(err)}`);
        }
      }
    });
    NativeBridge.setDensity(this.readDensity());
    this.updateAvoidArea(win);
  }

  onForeground(): void {
    AppStorage.setOrCreate(KEY_APP_FOREGROUND, true);
    NativeBridge.setDarkMode(this.context.config.colorMode === ConfigurationConstant.ColorMode.COLOR_MODE_DARK);
    NativeBridge.onForeground();
    hilog.info(DOMAIN, TAG, 'onForeground');
  }

  onBackPressed(): boolean {
    const handled = NativeBridge.backPressed();
    hilog.info(DOMAIN, TAG, `onBackPressed handled=${handled}`);
    return handled;
  }

  onConfigurationUpdate(newConfig: Configuration): void {
    const isDark = newConfig.colorMode === ConfigurationConstant.ColorMode.COLOR_MODE_DARK;
    NativeBridge.setDarkMode(isDark);
    if (this.windowClass !== undefined) {
      this.applyWindowBg(this.windowClass);
    }
  }

  onBackground(): void {
    AppStorage.setOrCreate(KEY_APP_FOREGROUND, false);
    NativeBridge.onBackground();
    hilog.info(DOMAIN, TAG, 'onBackground');
  }

  onWindowStageDestroy(): void {
    if (this.windowClass !== undefined) {
      try {
        this.windowClass.off('avoidAreaChange');
      } catch (err) {
        hilog.warn(DOMAIN, TAG, `off avoidAreaChange failed: ${JSON.stringify(err)}`);
      }
      this.windowClass = undefined;
    }
  }

  onDestroy(): void {
    hilog.info(DOMAIN, TAG, 'onDestroy');
  }

  private readDensity(): number {
    try {
      const disp = display.getDefaultDisplaySync();
      if (disp !== undefined && disp !== null && disp.densityPixels > 0) {
        return disp.densityPixels;
      }
    } catch (err) {
      hilog.warn(DOMAIN, TAG, `readDensity failed: ${JSON.stringify(err)}`);
    }
    return 1.0;
  }

  private updateAvoidArea(win: window.Window): void {
    try {
      const density = this.readDensity();
      const area = win.getWindowAvoidArea(window.AvoidAreaType.TYPE_SYSTEM);
      // avoidArea rect heights are in physical px; store logical px (vp).
      const topVp = Math.ceil(area.topRect.height / density);
      const sysBottomVp = Math.ceil(area.bottomRect.height / density);
      // In immersive mode the status bar is hidden so TYPE_SYSTEM's topRect can be 0;
      // TYPE_CUTOUT still reports the camera punch-hole / notch height.
      let cutoutTopVp = 0;
      try {
        const cutoutArea = win.getWindowAvoidArea(window.AvoidAreaType.TYPE_CUTOUT);
        cutoutTopVp = Math.ceil(cutoutArea.topRect.height / density);
      } catch (cutoutErr) {
        hilog.warn(DOMAIN, TAG, `cutout avoid area unavailable: ${JSON.stringify(cutoutErr)}`);
      }
      const resolvedTopVp = Math.max(topVp, cutoutTopVp);
      let navBottomVp = sysBottomVp;
      try {
        const navArea = win.getWindowAvoidArea(window.AvoidAreaType.TYPE_NAVIGATION_INDICATOR);
        if (navArea.visible) {
          navBottomVp = Math.max(navBottomVp, Math.ceil(navArea.bottomRect.height / density));
        }
      } catch (navErr) {
        hilog.warn(DOMAIN, TAG, `nav avoid area unavailable: ${JSON.stringify(navErr)}`);
      }
      navBottomVp = Math.max(navBottomVp, 20);
      AppStorage.setOrCreate('statusBarTopVp', resolvedTopVp);
      AppStorage.setOrCreate('navBarBottomVp', navBottomVp);

      // Software keyboard bottom overlap for Rune caret auto-reveal (`Cx::keyboard_inset`).
      let keyboardVp = 0;
      const kbArea = win.getWindowAvoidArea(window.AvoidAreaType.TYPE_KEYBOARD);
      if (kbArea.visible && kbArea.bottomRect.height > 0) {
        keyboardVp = Math.ceil(kbArea.bottomRect.height / density);
      }
      NativeBridge.setKeyboardInset(keyboardVp);
    } catch (err) {
      hilog.warn(DOMAIN, TAG, `updateAvoidArea failed: ${JSON.stringify(err)}`);
    }
  }
}
