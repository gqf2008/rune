// Emits User Timing (`performance.measure`) entries for Rune's first few web frames.
// Configure before startup with `globalThis.__runeFrameMeasures`:
//   - undefined / null: default (first 3 drawn frames)
//   - false / 0: disabled
//   - true: every drawn frame
//   - positive number N: first floor(N) drawn frames

export const DEFAULT_FRAME_MEASURES = 3;
const UNLIMITED_FRAME_MEASURES = 0xffffffff;

export function frameMeasureLimit(globalObj = globalThis) {
    const raw = globalObj?.__runeFrameMeasures;
    if (raw === undefined || raw === null) return DEFAULT_FRAME_MEASURES;
    if (raw === false) return 0;
    if (raw === true) return UNLIMITED_FRAME_MEASURES;
    if (typeof raw === 'number' && Number.isFinite(raw)) {
        if (raw <= 0) return 0;
        return Math.min(Math.floor(raw), UNLIMITED_FRAME_MEASURES);
    }
    return DEFAULT_FRAME_MEASURES;
}

export function perfNow(perfObj = globalThis.performance) {
    if (!perfObj || typeof perfObj.now !== 'function') return -1;
    const value = perfObj.now();
    return typeof value === 'number' && Number.isFinite(value) ? value : -1;
}

export function emitFrameMeasure(name, start, end, frame, perfObj = globalThis.performance) {
    if (!perfObj || typeof perfObj.measure !== 'function') return false;
    if (typeof name !== 'string' || !name) return false;
    if (!Number.isFinite(start) || !Number.isFinite(end) || start < 0) return false;
    const safeEnd = end >= start ? end : start;
    try {
        perfObj.measure(name, { start, end: safeEnd, detail: { frame } });
        return true;
    } catch {
        try {
            perfObj.measure(name, { start, end: safeEnd });
            return true;
        } catch {
            return false;
        }
    }
}
