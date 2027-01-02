(() => {
    const w = typeof window !== 'undefined' ? window : globalThis;
    const d = w && w.document;
    if (!w || !d || w.__runeStaticQueue) return;
    const MAX = 256;
    const SKIP_KEYS = new Set([
        'Tab', 'Shift', 'Control', 'Alt', 'Meta', 'CapsLock', 'NumLock',
        'ScrollLock', 'Dead', 'Process', 'Unidentified',
    ]);
    const events = [];
    const dirty = new Set();
    let active = true;

    function push(ev) {
        if (events.length < MAX) events.push(ev);
    }

    function staticRootOf(node) {
        for (let cur = node && node.nodeType === 3 ? node.parentElement : node; cur && cur.nodeType === 1; cur = cur.parentElement) {
            if (cur.hasAttribute && cur.hasAttribute('data-rune-static')) return cur;
        }
        return null;
    }

    function keyedControlOf(node, root) {
        for (let cur = node && node.nodeType === 3 ? node.parentElement : node; cur && cur.nodeType === 1; cur = cur.parentElement) {
            const key = cur.getAttribute && cur.getAttribute('data-rune-key');
            if (key) return { el: cur, key };
            if (cur === root) break;
        }
        return null;
    }

    function isField(el) {
        const tag = el && el.tagName;
        return tag === 'INPUT' || tag === 'TEXTAREA';
    }

    function readSel(el) {
        try {
            const s = el.selectionStart;
            const e = el.selectionEnd;
            if (typeof s === 'number' && typeof e === 'number') {
                return el.selectionDirection === 'backward' ? [e, s] : [s, e];
            }
        } catch (_) {}
        return null;
    }

    function flushDirty() {
        if (!dirty.size) return;
        for (const el of dirty) {
            const key = el.getAttribute && el.getAttribute('data-rune-key');
            if (!key || !staticRootOf(el)) continue;
            const ev = { k: 'value', p: key, v: typeof el.value === 'string' ? el.value : '' };
            const sel = readSel(el);
            if (sel) { ev.a = sel[0]; ev.f = sel[1]; }
            push(ev);
        }
        dirty.clear();
    }

    function onInput(e) {
        if (!active) return;
        const t = e && e.target;
        if (!isField(t) || !staticRootOf(t)) return;
        if (t.getAttribute && t.getAttribute('data-rune-key')) dirty.add(t);
    }

    function onClick(e) {
        if (!active || !e || e.defaultPrevented) return;
        if (typeof e.button === 'number' && e.button !== 0) return;
        const t = e.target;
        const root = staticRootOf(t);
        if (!root) return;
        const hit = keyedControlOf(t, root);
        if (!hit || isField(hit.el) || hit.el.disabled) return;
        flushDirty();
        push({ k: 'press', p: hit.key });
    }

    function hasInteractiveStatic() {
        if (!d.querySelectorAll) return false;
        const roots = d.querySelectorAll('[data-rune-static]');
        for (let i = 0; i < roots.length; i++) {
            const r = roots[i];
            if (r.tagName === 'STYLE' || r.tagName === 'SCRIPT') continue;
            if ((r.hasAttribute && r.hasAttribute('data-rune-key')) || (r.querySelector && r.querySelector('[data-rune-key]'))) {
                return true;
            }
        }
        return false;
    }

    function onKeyDown(e) {
        if (!active || !e || e.defaultPrevented || e.isComposing) return;
        const key = e.key;
        if (!key || SKIP_KEYS.has(key)) return;
        const t = e.target;
        const root = staticRootOf(t);
        if (!root) {
            if (t !== d.body && t !== d.documentElement) return;
            if (!hasInteractiveStatic()) return;
            flushDirty();
            push({
                k: 'key', p: '', key, code: e.code || '',
                shift: !!e.shiftKey, ctrl: !!e.ctrlKey, alt: !!e.altKey, meta: !!e.metaKey,
                repeat: !!e.repeat,
            });
            return;
        }
        const hit = keyedControlOf(t, root);
        if (isField(t)) {
            if (!hit) return;
            const isTextarea = t.tagName === 'TEXTAREA';
            const submit = key === 'Enter' && (!isTextarea || e.ctrlKey || e.metaKey);
            if (!submit && key !== 'Escape') return;
        } else if (hit && (hit.el.tagName === 'BUTTON' || hit.el.tagName === 'A') && (key === 'Enter' || key === ' ')) {
            // Native button activation fires `click` (recorded by onClick); links navigate natively.
            return;
        } else if (!hit && !hasInteractiveStatic()) {
            return;
        }
        flushDirty();
        push({
            k: 'key', p: hit ? hit.key : '', key, code: e.code || '',
            shift: !!e.shiftKey, ctrl: !!e.ctrlKey, alt: !!e.altKey, meta: !!e.metaKey,
            repeat: !!e.repeat,
        });
    }

    function stop() {
        if (!active) return;
        active = false;
        d.removeEventListener('input', onInput, true);
        d.removeEventListener('click', onClick, true);
        d.removeEventListener('keydown', onKeyDown, true);
    }

    function drain() {
        flushDirty();
        stop();
        return events.splice(0, events.length);
    }

    d.addEventListener('input', onInput, true);
    d.addEventListener('click', onClick, true);
    d.addEventListener('keydown', onKeyDown, true);
    w.__runeStaticQueue = { events, drain, stop };
})();
