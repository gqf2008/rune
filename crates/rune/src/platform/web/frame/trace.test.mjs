import assert from 'node:assert/strict';
import test from 'node:test';
import { DEFAULT_FRAME_MEASURES, emitFrameMeasure, frameMeasureLimit, perfNow } from './trace.js';

test('frameMeasureLimit parses default, boolean, and numeric overrides', () => {
    assert.equal(frameMeasureLimit({}), DEFAULT_FRAME_MEASURES);
    assert.equal(frameMeasureLimit({ __runeFrameMeasures: null }), DEFAULT_FRAME_MEASURES);
    assert.equal(frameMeasureLimit({ __runeFrameMeasures: false }), 0);
    assert.equal(frameMeasureLimit({ __runeFrameMeasures: 0 }), 0);
    assert.equal(frameMeasureLimit({ __runeFrameMeasures: -4 }), 0);
    assert.equal(frameMeasureLimit({ __runeFrameMeasures: true }), 0xffffffff);
    assert.equal(frameMeasureLimit({ __runeFrameMeasures: 1 }), 1);
    assert.equal(frameMeasureLimit({ __runeFrameMeasures: 5.9 }), 5);
    assert.equal(frameMeasureLimit({ __runeFrameMeasures: 1e20 }), 0xffffffff);
    assert.equal(frameMeasureLimit({ __runeFrameMeasures: Number.NaN }), DEFAULT_FRAME_MEASURES);
    assert.equal(frameMeasureLimit({ __runeFrameMeasures: 'invalid' }), DEFAULT_FRAME_MEASURES);
});

test('perfNow returns finite timestamps or -1 when unavailable', () => {
    assert.equal(perfNow(null), -1);
    assert.equal(perfNow({}), -1);
    assert.equal(perfNow({ now: () => Number.NaN }), -1);
    assert.equal(perfNow({ now: () => 42.5 }), 42.5);
});

test('emitFrameMeasure records detail, clamps end, falls back without detail, and tolerates errors', () => {
    const calls = [];
    const okPerf = {
        measure(name, opts) {
            calls.push({ name, opts });
        },
    };
    assert.equal(emitFrameMeasure('rune:frame:poll', 10, 14.5, 0, okPerf), true);
    assert.equal(emitFrameMeasure('rune:frame:layout', 20, 19, 1, okPerf), true);
    assert.deepEqual(calls, [
        { name: 'rune:frame:poll', opts: { start: 10, end: 14.5, detail: { frame: 0 } } },
        { name: 'rune:frame:layout', opts: { start: 20, end: 20, detail: { frame: 1 } } },
    ]);

    const fallbackCalls = [];
    const noDetailPerf = {
        measure(name, opts) {
            if ('detail' in opts) throw new TypeError('detail unsupported');
            fallbackCalls.push({ name, opts });
        },
    };
    assert.equal(emitFrameMeasure('rune:frame:present', 30, 32, 2, noDetailPerf), true);
    assert.deepEqual(fallbackCalls, [
        { name: 'rune:frame:present', opts: { start: 30, end: 32 } },
    ]);

    assert.equal(emitFrameMeasure('', 1, 2, 0, okPerf), false);
    assert.equal(emitFrameMeasure('rune:frame:poll', -1, 2, 0, okPerf), false);
    assert.equal(emitFrameMeasure('rune:frame:poll', Number.NaN, 2, 0, okPerf), false);
    assert.equal(emitFrameMeasure('rune:frame:poll', 1, 2, 0, null), false);
    assert.equal(
        emitFrameMeasure('rune:frame:poll', 1, 2, 0, { measure() { throw new Error('boom'); } }),
        false,
    );
});
