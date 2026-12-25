import { pasteboard } from '@kit.BasicServicesKit';
import { fileIo as fs, picker } from '@kit.CoreFileKit';
import { photoAccessHelper } from '@kit.MediaLibraryKit';
import { abilityAccessCtrl, common, Permissions, wantAgent } from '@kit.AbilityKit';
import { notificationManager } from '@kit.NotificationKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { NativeBridge } from './NativeBridge';

const DOMAIN: number = 0x5200;
const TAG: string = 'RuneHostServices';
const MAX_OPEN_SAVE_FDS: number = 32;
const MAX_NOTIFY_META: number = 256;

interface NotifyPostMsg {
  numId: number;
  id: string;
  title: string;
  body: string;
  group: string;
  slot: number;
  urgency: number;
  openUrl: string;
  clickJson: string;
}

interface NotifyMeta {
  origId: string;
  group: string;
  title: string;
}

interface DeliveredCacheItem {
  id: string;
  group: string | null;
  title: string;
}

interface PickerFilterItem {
  name: string;
  exts: Array<string>;
}

interface PickerRequest {
  id: number;
  kind: string;
  multiple?: boolean;
  title?: string;
  fileName?: string | null;
  maxSelect?: number;
  filter?: string;
  filters?: Array<PickerFilterItem>;
}

class PickResultMsg {
  paths: Array<string> = [];
  cancelled: boolean = false;
  error: string = '';
}

/**
 * ArkTS host services registered with the C++ bridge via `NativeBridge.setHostServices`.
 *
 * - `openUrl` opens external links through `UIAbilityContext.openLink`.
 * - `clipboardWrite` / `clipboardRead` / `clipboardClear` run synchronous `@ohos.pasteboard`
 *   calls on the ArkUI UI thread (called by C++ on behalf of Rust's clipboard worker thread).
 * - `presentFileDialog` pulls up `DocumentViewPicker` or `photoAccessHelper.PhotoViewPicker`
 *   and delivers a JSON completion message through `NativeBridge.completeFileDialog`.
 *   Opened files are copied into app sandbox `cacheDir` so Rust `FileHandle` paths work natively.
 *   Save targets are kept open (`fs.File`) and exposed as `/proc/self/fd/<fd>` so Rust writes land
 *   directly at the user-selected destination without extra copy-back.
 */
export class HostServices {
  private context: common.UIAbilityContext;
  private pb: pasteboard.SystemPasteboard | undefined = undefined;
  private saveFiles: Map<number, fs.File> = new Map();
  private notifyMeta: Map<number, NotifyMeta> = new Map();
  private deliveredCache: Array<DeliveredCacheItem> = [];
  private micGrantedCache: boolean = false;

  constructor(context: common.UIAbilityContext) {
    this.context = context;
    try {
      const pb = pasteboard.getSystemPasteboard();
      this.pb = pb;
      pb.on('update', () => {
        NativeBridge.notifyClipboardChanged();
      });
    } catch (err) {
      hilog.warn(DOMAIN, TAG, `pasteboard observer unavailable: ${JSON.stringify(err)}`);
    }
  }

  openUrl(url: string): boolean {
    if (url.length === 0) {
      return false;
    }
    try {
      this.context.openLink(url).then(() => {
        hilog.info(DOMAIN, TAG, 'openLink resolved');
      }).catch((err: Object) => {
        hilog.warn(DOMAIN, TAG, `openLink rejected: ${JSON.stringify(err)}`);
      });
      return true;
    } catch (err) {
      hilog.warn(DOMAIN, TAG, `openLink failed: ${JSON.stringify(err)}`);
      return false;
    }
  }

  clipboardWrite(text: string, html: string, secret: boolean): boolean {
    void secret;
    if (this.pb === undefined) {
      return false;
    }
    try {
      const data = html.length > 0
        ? pasteboard.createData(pasteboard.MIMETYPE_TEXT_HTML, html)
        : pasteboard.createData(pasteboard.MIMETYPE_TEXT_PLAIN, text);
      this.pb.setDataSync(data);
      return true;
    } catch (err) {
      hilog.warn(DOMAIN, TAG, `clipboardWrite failed: ${JSON.stringify(err)}`);
      return false;
    }
  }

  clipboardRead(): string {
    if (this.pb === undefined) {
      return '';
    }
    try {
      if (!this.pb.hasDataSync()) {
        return '';
      }
      const data = this.pb.getDataSync();
      return data.getPrimaryText();
    } catch (err) {
      hilog.warn(DOMAIN, TAG, `clipboardRead failed: ${JSON.stringify(err)}`);
      return '';
    }
  }

  clipboardClear(): boolean {
    if (this.pb === undefined) {
      return false;
    }
    try {
      this.pb.clearDataSync();
      return true;
    } catch (err) {
      hilog.warn(DOMAIN, TAG, `clipboardClear failed: ${JSON.stringify(err)}`);
      return false;
    }
  }

  presentFileDialog(json: string): boolean {
    let req: PickerRequest;
    try {
      req = JSON.parse(json) as PickerRequest;
    } catch (err) {
      hilog.warn(DOMAIN, TAG, `bad picker request json: ${json}`);
      return false;
    }
    const id = req.id;
    this.runPicker(req).then((msg: PickResultMsg) => {
      NativeBridge.completeFileDialog(id, JSON.stringify(msg));
    }).catch((err: Object) => {
      const msg = new PickResultMsg();
      msg.error = `picker error: ${JSON.stringify(err)}`;
      NativeBridge.completeFileDialog(id, JSON.stringify(msg));
    });
    return true;
  }

  private async runPicker(req: PickerRequest): Promise<PickResultMsg> {
    try {
      if (req.kind === 'photo') {
        return await this.pickPhotos(req);
      }
      if (req.kind === 'save') {
        return await this.saveDocument(req);
      }
      return await this.openDocuments(req);
    } catch (err) {
      const msg = new PickResultMsg();
      msg.error = JSON.stringify(err);
      return msg;
    }
  }

  private buildFilters(items: Array<PickerFilterItem> | undefined): Array<string> | undefined {
    if (items === undefined || items.length === 0) {
      return undefined;
    }
    const out: Array<string> = [];
    for (const item of items) {
      const exts: Array<string> = [];
      for (const raw of item.exts) {
        if (raw.includes('/')) {
          // MIME filter (e.g. image/png) is not an extension suffix filter on OHOS.
          continue;
        }
        let e = raw.startsWith('*.') ? raw.substring(2) : raw;
        if (e.startsWith('.')) {
          e = e.substring(1);
        }
        if (e.length > 0) {
          exts.push(e);
        }
      }
      if (exts.length > 0) {
        const label = item.name.length > 0 ? item.name : exts.join(',');
        out.push(`${label}|${exts.join(',')}`);
      }
    }
    return out.length > 0 ? out : undefined;
  }

  private async openDocuments(req: PickerRequest): Promise<PickResultMsg> {
    const opt = new picker.DocumentSelectOptions();
    const multiple = req.multiple === true;
    opt.maxSelectNumber = multiple ? 50 : 1;
    const suffixes = this.buildFilters(req.filters);
    if (suffixes !== undefined) {
      opt.fileSuffixFilters = suffixes;
    }
    const dp = new picker.DocumentViewPicker(this.context);
    const uris: Array<string> = await dp.select(opt);
    const msg = new PickResultMsg();
    if (uris.length === 0) {
      msg.cancelled = true;
      return msg;
    }
    for (let i = 0; i < uris.length; ++i) {
      try {
        const localPath = this.copyUriToCache(uris[i], i);
        msg.paths.push(localPath);
      } catch (err) {
        msg.error = `failed to import selected file: ${JSON.stringify(err)}`;
        return msg;
      }
    }
    if (msg.paths.length === 0) {
      msg.cancelled = true;
    }
    return msg;
  }

  private async saveDocument(req: PickerRequest): Promise<PickResultMsg> {
    const opt = new picker.DocumentSaveOptions();
    let name = 'export.txt';
    if (req.fileName !== undefined && req.fileName !== null && req.fileName.length > 0) {
      name = this.safeBaseName(req.fileName);
    }
    opt.newFileNames = [name];
    const dp = new picker.DocumentViewPicker(this.context);
    const uris: Array<string> = await dp.save(opt);
    const msg = new PickResultMsg();
    if (uris.length === 0) {
      msg.cancelled = true;
      return msg;
    }
    try {
      const f = fs.openSync(uris[0], fs.OpenMode.READ_WRITE);
      this.rememberSaveFile(f);
      msg.paths.push(`/proc/self/fd/${f.fd}`);
    } catch (err) {
      msg.error = `failed to open save target: ${JSON.stringify(err)}`;
    }
    return msg;
  }

  private async pickPhotos(req: PickerRequest): Promise<PickResultMsg> {
    const opt = new photoAccessHelper.PhotoSelectOptions();
    if (req.filter === 'videos') {
      opt.MIMEType = photoAccessHelper.PhotoViewMIMETypes.VIDEO_TYPE;
    } else if (req.filter === 'images-and-videos') {
      opt.MIMEType = photoAccessHelper.PhotoViewMIMETypes.IMAGE_VIDEO_TYPE;
    } else {
      opt.MIMEType = photoAccessHelper.PhotoViewMIMETypes.IMAGE_TYPE;
    }
    const limit = req.maxSelect !== undefined && req.maxSelect !== null && req.maxSelect > 0 ? req.maxSelect : 1;
    opt.maxSelectNumber = Math.min(Math.max(1, limit), 50);
    const pv = new photoAccessHelper.PhotoViewPicker();
    const result: photoAccessHelper.PhotoSelectResult = await pv.select(opt);
    const uris: Array<string> = result.photoUris;
    const msg = new PickResultMsg();
    if (uris.length === 0) {
      msg.cancelled = true;
      return msg;
    }
    for (let i = 0; i < uris.length; ++i) {
      try {
        msg.paths.push(this.copyUriToCache(uris[i], i));
      } catch (err) {
        msg.error = `failed to import photo: ${JSON.stringify(err)}`;
        return msg;
      }
    }
    return msg;
  }

  private rememberSaveFile(f: fs.File): void {
    this.saveFiles.set(f.fd, f);
    while (this.saveFiles.size > MAX_OPEN_SAVE_FDS) {
      const firstKey = this.saveFiles.keys().next().value as number;
      const old = this.saveFiles.get(firstKey);
      this.saveFiles.delete(firstKey);
      if (old !== undefined) {
        this.closeQuiet(old);
      }
    }
  }

  private closeQuiet(f: fs.File): void {
    try {
      fs.closeSync(f);
    } catch (_) {
      // already closed
    }
  }

  private safeBaseName(raw: string): string {
    const base = raw.split('/').pop() || 'file';
    const cleaned = base.replace(/[\\:*?"<>|\s]/g, '_');
    return cleaned.length > 0 ? cleaned : 'file';
  }

  private uriBaseName(uri: string, fallback: string): string {
    try {
      const clean = uri.split('?')[0].split('#')[0];
      const tail = clean.split('/').pop() || fallback;
      return this.safeBaseName(decodeURIComponent(tail));
    } catch (_) {
      return fallback;
    }
  }

  private copyUriToCache(uri: string, index: number): string {
    const dir = `${this.context.cacheDir}/rune_picked`;
    try {
      fs.mkdirSync(dir, true);
    } catch (_) {
      // directory already exists
    }
    const destPath = `${dir}/${Date.now()}_${index}_${this.uriBaseName(uri, 'picked.bin')}`;
    const src = fs.openSync(uri, fs.OpenMode.READ_ONLY);
    try {
      const dst = fs.openSync(destPath, fs.OpenMode.READ_WRITE | fs.OpenMode.CREATE);
      try {
        fs.copyFileSync(src.fd, dst.fd);
      } finally {
        this.closeQuiet(dst);
      }
    } finally {
      this.closeQuiet(src);
    }
    return destPath;
  }

  // --- Local notifications (`rune-notify` C hooks call these on the ArkUI UI thread) ---

  notificationEnabled(): boolean {
    try {
      return notificationManager.isNotificationEnabledSync();
    } catch (_) {
      return false;
    }
  }

  postNotification(jsonStr: string): boolean {
    try {
      const msg = JSON.parse(jsonStr) as NotifyPostMsg;
      const enabled = this.notificationEnabled();
      if (!enabled) {
        this.requestNotificationEnable();
        return false;
      }
      this.rememberNotifyMeta(msg.numId, { origId: msg.id, group: msg.group, title: msg.title });
      this.upsertDeliveredCache({ id: msg.id, group: msg.group.length > 0 ? msg.group : null, title: msg.title });
      this.publishNotification(msg).catch((err: Error) => {
        hilog.error(DOMAIN, TAG, `notify publish catch: ${JSON.stringify(err)}`);
      });
      return true;
    } catch (err) {
      hilog.error(DOMAIN, TAG, `postNotification parse failed: ${JSON.stringify(err)}`);
      return false;
    }
  }

  private async publishNotification(msg: NotifyPostMsg): Promise<void> {
    try {
      const agent = await wantAgent.getWantAgent({
        wants: [{
          bundleName: this.context.abilityInfo.bundleName,
          abilityName: this.context.abilityInfo.name,
          parameters: {
            runeNotifyClick: msg.clickJson,
            runeNotifyOpenUrl: msg.openUrl
          }
        }],
        operationType: wantAgent.OperationType.START_ABILITY,
        requestCode: msg.numId
      });
      const request: notificationManager.NotificationRequest = {
        id: msg.numId,
        notificationSlotType: msg.slot === 1
          ? notificationManager.SlotType.SOCIAL_COMMUNICATION
          : notificationManager.SlotType.SERVICE_INFORMATION,
        content: {
          notificationContentType: notificationManager.ContentType.NOTIFICATION_CONTENT_BASIC_TEXT,
          normal: {
            title: msg.title,
            text: msg.body
          }
        },
        groupName: msg.group.length > 0 ? msg.group : undefined,
        wantAgent: agent,
        tapDismissed: true
      };
      await notificationManager.publish(request);
      hilog.info(DOMAIN, TAG, 'notify publish ok numId=%{public}d', msg.numId);
      this.refreshDeliveredCache().catch(() => {});
    } catch (err) {
      hilog.error(DOMAIN, TAG, 'notify publish failed: %{public}s', JSON.stringify(err));
    }
  }

  cancelNotifications(idsJson: string): boolean {
    try {
      const nums = JSON.parse(idsJson) as Array<number>;
      const removed = new Set<string>();
      for (const n of nums) {
        notificationManager.cancel(n).catch(() => {});
        const meta = this.notifyMeta.get(n);
        removed.add(meta !== undefined ? meta.origId : String(n));
        this.notifyMeta.delete(n);
      }
      this.deliveredCache = this.deliveredCache.filter((it) => !removed.has(it.id));
      this.refreshDeliveredCache().catch(() => {});
      return true;
    } catch (_) {
      return false;
    }
  }

  cancelNotificationGroup(group: string): boolean {
    try {
      notificationManager.cancelGroup(group).catch(() => {});
      this.deliveredCache = this.deliveredCache.filter((it) => it.group !== group);
      return true;
    } catch (_) {
      return false;
    }
  }

  listDeliveredNotifications(): string {
    this.refreshDeliveredCache().catch(() => {});
    return JSON.stringify(this.deliveredCache);
  }

  requestNotificationEnable(): boolean {
    try {
      notificationManager.requestEnableNotification(this.context)
        .then(() => {
          NativeBridge.completeNotificationPermission(this.notificationEnabled());
        })
        .catch((err: Error) => {
          hilog.info(DOMAIN, TAG, `requestEnableNotification rejected: ${JSON.stringify(err)}`);
          NativeBridge.completeNotificationPermission(this.notificationEnabled());
        });
      return true;
    } catch (err) {
      hilog.error(DOMAIN, TAG, `requestNotificationEnable failed: ${JSON.stringify(err)}`);
      return false;
    }
  }

  private async refreshDeliveredCache(): Promise<void> {
    try {
      const active = await notificationManager.getActiveNotifications();
      const next: Array<DeliveredCacheItem> = [];
      for (const r of active) {
        const meta = r.id !== undefined ? this.notifyMeta.get(r.id) : undefined;
        const basic = r.content?.normal;
        next.push({
          id: meta !== undefined ? meta.origId : String(r.id ?? ''),
          group: r.groupName ?? (meta !== undefined ? meta.group : null),
          title: meta !== undefined ? meta.title : (basic?.title ?? '')
        });
      }
      this.deliveredCache = next;
    } catch (_) {
      // keep last known snapshot
    }
  }

  private rememberNotifyMeta(numId: number, meta: NotifyMeta): void {
    if (this.notifyMeta.has(numId)) {
      this.notifyMeta.delete(numId);
    }
    this.notifyMeta.set(numId, meta);
    while (this.notifyMeta.size > MAX_NOTIFY_META) {
      let oldest: number | undefined = undefined;
      for (const k of this.notifyMeta.keys()) {
        oldest = k;
        break;
      }
      if (oldest === undefined) {
        break;
      }
      this.notifyMeta.delete(oldest);
    }
  }

  private upsertDeliveredCache(item: DeliveredCacheItem): void {
    this.deliveredCache = this.deliveredCache.filter((it) => it.id !== item.id);
    this.deliveredCache.push(item);
  }

  micPermissionGranted(): boolean {
    if (this.micGrantedCache) {
      return true;
    }
    try {
      const atManager = abilityAccessCtrl.createAtManager();
      const tokenId = this.context.applicationInfo.accessTokenId;
      const st = atManager.checkAccessTokenSync(tokenId, 'ohos.permission.MICROPHONE');
      return st === abilityAccessCtrl.GrantStatus.PERMISSION_GRANTED;
    } catch (_) {
      return false;
    }
  }

  requestMicrophonePermission(): boolean {
    try {
      if (this.micPermissionGranted()) {
        this.micGrantedCache = true;
        NativeBridge.completeMicrophonePermission(true);
        return true;
      }
      const atManager = abilityAccessCtrl.createAtManager();
      atManager.requestPermissionsFromUser(this.context, ['ohos.permission.MICROPHONE'])
        .then((res) => {
          const granted = res.authResults.length > 0 &&
            res.authResults[0] === abilityAccessCtrl.GrantStatus.PERMISSION_GRANTED;
          this.micGrantedCache = granted;
          hilog.info(DOMAIN, TAG, 'mic permission result granted=%{public}s', String(granted));
          NativeBridge.completeMicrophonePermission(granted);
        })
        .catch((err: Error) => {
          hilog.error(DOMAIN, TAG, `mic permission prompt failed: ${JSON.stringify(err)}`);
          this.micGrantedCache = false;
          NativeBridge.completeMicrophonePermission(false);
        });
      return true;
    } catch (err) {
      hilog.error(DOMAIN, TAG, `requestMicrophonePermission threw: ${JSON.stringify(err)}`);
      return false;
    }
  }

  private permissionNamesForKind(kind: number): Array<Permissions> {
    switch (kind) {
      case 1:
        return ['ohos.permission.MICROPHONE'];
      case 2:
        return ['ohos.permission.CAMERA'];
      case 3:
        return ['ohos.permission.APPROXIMATELY_LOCATION'];
      case 4:
        return ['ohos.permission.APPROXIMATELY_LOCATION', 'ohos.permission.LOCATION'];
      case 5:
        return ['ohos.permission.LOCATION_IN_BACKGROUND'];
      case 6:
        return ['ohos.permission.READ_IMAGEVIDEO'];
      case 7:
        return ['ohos.permission.WRITE_IMAGEVIDEO'];
      case 8:
        return ['ohos.permission.ACCESS_BLUETOOTH'];
      default:
        return [];
    }
  }

  /** Tri-state check for Rust permission bridge: 1 granted, 2 denied, 0 unknown kind/error. */
  checkRuntimePermission(kind: number): number {
    const names = this.permissionNamesForKind(kind);
    if (names.length === 0) {
      return 0;
    }
    try {
      const atManager = abilityAccessCtrl.createAtManager();
      const tokenId = this.context.applicationInfo.accessTokenId;
      for (const name of names) {
        const st = atManager.checkAccessTokenSync(tokenId, name);
        if (st !== abilityAccessCtrl.GrantStatus.PERMISSION_GRANTED) {
          return 2;
        }
      }
      return 1;
    } catch (err) {
      hilog.error(DOMAIN, TAG, `checkRuntimePermission failed: ${JSON.stringify(err)}`);
      return 0;
    }
  }

  /** Starts an async runtime permission prompt; result is delivered via NAPI completion callback. */
  requestRuntimePermission(kind: number, requestId: number): boolean {
    const names = this.permissionNamesForKind(kind);
    if (names.length === 0) {
      return false;
    }
    try {
      if (this.checkRuntimePermission(kind) === 1) {
        NativeBridge.completeOhosRuntimePermission(kind, requestId, true);
        return true;
      }
      const atManager = abilityAccessCtrl.createAtManager();
      atManager.requestPermissionsFromUser(this.context, names)
        .then((res) => {
          let granted = res.authResults.length === names.length;
          for (const r of res.authResults) {
            if (r !== abilityAccessCtrl.GrantStatus.PERMISSION_GRANTED) {
              granted = false;
            }
          }
          hilog.info(DOMAIN, TAG, 'runtime permission result kind=%{public}d granted=%{public}s', kind, String(granted));
          NativeBridge.completeOhosRuntimePermission(kind, requestId, granted);
        })
        .catch((err: Error) => {
          hilog.error(DOMAIN, TAG, `runtime permission prompt failed: ${JSON.stringify(err)}`);
          NativeBridge.completeOhosRuntimePermission(kind, requestId, false);
        });
      return true;
    } catch (err) {
      hilog.error(DOMAIN, TAG, `requestRuntimePermission threw: ${JSON.stringify(err)}`);
      return false;
    }
  }
}
