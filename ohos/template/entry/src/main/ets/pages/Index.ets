import { display, NodeContent } from '@kit.ArkUI';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { NativeBridge } from '../common/NativeBridge';

const DOMAIN: number = 0x5200;
const TAG: string = 'RuneIndex';

/** Maps ArkUI TouchType (Down=0, Up=1, Move=2, Cancel=3) to Rust action codes. */
function mapTouchAction(type: TouchType): number {
  switch (type) {
    case TouchType.Down:
      return 0;
    case TouchType.Up:
      return 1;
    case TouchType.Move:
      return 2;
    case TouchType.Cancel:
      return 3;
    default:
      return -1;
  }
}

@Entry
@Component
struct Index {
  @StorageLink('appForeground') @Watch('onAppForegroundChange') appForeground: boolean = true;
  @StorageLink('statusBarTopVp') @Watch('onTopInsetChange') statusBarTopVp: number = 0;
  @StorageLink('navBarBottomVp') navBarBottomVp: number = 0;
  @StorageLink('appBarBgHex') appBarBgHex: string = '#121314';
  private rootSlot: NodeContent = new NodeContent();
  private stackGlobalX: number = 0;
  private stackGlobalY: number = 0;

  aboutToAppear(): void {
    try {
      const disp = display.getDefaultDisplaySync();
      if (disp !== undefined && disp !== null && disp.densityPixels > 0) {
        NativeBridge.setDensity(disp.densityPixels);
      }
    } catch (err) {
      console.warn(`[Index] density query failed: ${JSON.stringify(err)}`);
    }
    NativeBridge.start();
    if (this.appForeground) {
      NativeBridge.onForeground();
    }
  }

  onAppForegroundChange(): void {
    if (this.appForeground) {
      NativeBridge.onForeground();
    } else {
      NativeBridge.onBackground();
    }
  }

  onTopInsetChange(): void {
    NativeBridge.setSurfaceOrigin(this.stackGlobalX, this.stackGlobalY + this.statusBarTopVp);
  }

  private reportAreaOrigin(area: Area): void {
    const gx = typeof area.globalPosition.x === 'number' ? area.globalPosition.x : 0;
    const gy = typeof area.globalPosition.y === 'number' ? area.globalPosition.y : 0;
    this.stackGlobalX = gx;
    this.stackGlobalY = gy;
    NativeBridge.setSurfaceOrigin(gx, gy + this.statusBarTopVp);
  }

  private handleTouch(event: TouchEvent): void {
    const action = mapTouchAction(event.type);
    if (action < 0) {
      return;
    }
    // Forward only touches whose state changed in this event. Falling back to
    // `event.touches` would re-emit already-held fingers with this event's type.
    if (event.changedTouches === undefined || event.changedTouches.length === 0) {
      return;
    }
    for (const point of event.changedTouches) {
      // Touch point is relative to Stack's top-left; subtract the top safe-area padding so
      // coordinates match the XComponent / Rune surface origin.
      NativeBridge.dispatchTouch(action, point.id, point.x, point.y - this.statusBarTopVp);
    }
  }

  onBackPress(): boolean {
    const handled = NativeBridge.backPressed();
    hilog.info(DOMAIN, TAG, `onBackPress handled=${handled}`);
    return handled;
  }

  build() {
    Stack() {
      // Native XComponent (created via OH_ArkUI_Node_Create in C++) mounted into
      // this NodeContent slot and driven by OH_ArkUI_SurfaceHolder callbacks.
      ContentSlot(this.rootSlot)
    }
    .width('100%')
    .height('100%')
    .padding({ top: this.statusBarTopVp, bottom: this.navBarBottomVp })
    .backgroundColor(this.appBarBgHex)
    .expandSafeArea([SafeAreaType.SYSTEM], [SafeAreaEdge.TOP, SafeAreaEdge.BOTTOM])
    .onAreaChange((_oldArea: Area, newArea: Area) => {
      this.reportAreaOrigin(newArea);
    })
    .onAttach(() => {
      NativeBridge.setSurfaceOrigin(this.stackGlobalX, this.stackGlobalY + this.statusBarTopVp);
      NativeBridge.bindSurface(this.rootSlot);
    })
    .onDetach(() => {
      NativeBridge.unbindSurface();
    })
    .onTouch((event: TouchEvent) => {
      this.handleTouch(event);
    })
  }
}
