// shims/stream_web.js — the node:stream/web surface, extracted from node_shims.js for
// parallel ownership (stream C, YTM-SANDBOX-AUDIT.md wall-5 split). Evaluated after
// node_shims.js in the same QuickJS context; installs globalThis.ReadableStream (a
// web-platform global in Node truth) and globalThis.__foliumShimStreamWeb, which
// node_shims's __nodeBuiltin reads lazily.
//
// Fidelity fixed against real-Node truth (fixtures main_entry_stream_fs_surface.rs):
// enqueue after close/error throws a TypeError, close() twice throws, desiredSize counts
// down from the high water mark — with the constructor's second-argument queuing strategy
// honored, since youtubei.js's download stream sizes chunks by byteLength — reader.closed
// is a real promise that resolves on close and rejects on error, releaseLock detaches
// (later reads reject, the stream unlocks for a new reader), and pulling follows the
// spec's call-pull-if-needed / pull-again discipline: one eager pull after start, re-pulls
// driven by reads draining the queue, no dependence on microtask interleaving order
// (the pre-split one-shot cascade deadlocked under QuickJS's ordering when a read landed
// mid-chain — the exact silent-stall shape of wall 5).
(function () {
/* stream/web — a compact pull-driven ReadableStream covering what googlevideo's SabrStream
   and youtubei.js use: start/pull/cancel sources, controller enqueue/close/error, queuing
   strategies, getReader(), async iteration, reader.closed, releaseLock. Not a full spec
   implementation: no tee/pipeThrough/pipeTo. */
const invalidState = (what) => {
    const error = new TypeError(`Invalid state: ${what}`);
    return error;
};

// Internal marker: ReadableStream.from-backed sources carry their demand lazily, keyed by
// a symbol nothing outside this file can forge.
const LAZY_PULL = Symbol('folium.stream.lazyPull');

class WebReadableStream {
    constructor(source = {}, strategy = {}) {
        this._queue = [];
        this._queueSize = 0;
        this._waiters = [];
        this._closed = false;
        this._closeRequested = false;
        this._errored = null;
        this._cancelled = false;
        this._pulling = false;
        this._pullAgain = false;
        this._reader = null;
        // The queuing strategy, exactly the spec's shape: highWaterMark defaults 1, size
        // defaults 1 per chunk. youtubei.js's download stream passes byteLength sizing.
        this._hwm = typeof strategy.highWaterMark === 'number' ? strategy.highWaterMark : 1;
        this._size = typeof strategy.size === 'function' ? strategy.size : () => 1;
        const stream = this;
        this._controller = {
            enqueue(chunk) {
                // Node truth: enqueueing into a closed or errored controller throws.
                if (stream._closeRequested || stream._closed) throw invalidState('Controller is already closed');
                if (stream._errored) throw invalidState('Controller is errored');
                if (stream._cancelled) throw invalidState('Controller is already closed');
                const waiter = stream._waiters.shift();
                if (waiter) waiter({ value: chunk, done: false });
                else {
                    stream._queue.push(chunk);
                    stream._queueSize += stream._sizeOf(chunk);
                    // Node truth: enqueueing is what drives re-pulling — a pull that enqueues
                    // chunks is pulled again while desiredSize stays positive (bytePulls=2
                    // filling hwm 4 with 2-byte chunks), while a pull that enqueues nothing is
                    // not (emptyPulls=1). During an in-flight pull this lands as pullAgain.
                    stream._callPullIfNeeded();
                }
            },
            close() {
                // Node truth: close() on a closing or closed controller throws.
                if (stream._closeRequested || stream._closed) throw invalidState('Controller is already closed');
                if (stream._errored) throw invalidState('Controller is errored');
                stream._closeRequested = true;
                stream._finishClose();
            },
            error(reason) {
                if (stream._closed || stream._errored || stream._cancelled) return;
                stream._errored = reason instanceof Error ? reason : new Error(String(reason));
                stream._closed = true;
                while (stream._waiters.length) {
                    const waiter = stream._waiters.shift();
                    waiter(null, stream._errored);
                }
                if (stream._reader) stream._reader._settleClosed(stream._errored);
            },
            // Node truth: highWaterMark minus the queued total size — negative when the
            // queue outgrows the mark.
            get desiredSize() { return stream._desiredSize(); },
        };
        this._pull = typeof source.pull === 'function' ? source.pull.bind(source) : null;
        this._cancelSource = typeof source.cancel === 'function' ? source.cancel.bind(source) : null;
        if (typeof source.start === 'function') source.start(this._controller);
        // Node truth: one pull fires eagerly after start while desiredSize is positive,
        // reader or no reader — the spec's initial call-pull-if-needed. Iterator-backed
        // streams (ReadableStream.from) are the exception measured upstream: the iterator
        // does not advance before the first read (fromLazyBeforeRead=0), so their demand
        // is strictly read-driven.
        if (!source[LAZY_PULL]) this._callPullIfNeeded();
    }
    _sizeOf(chunk) {
        try {
            const size = this._size(chunk);
            return typeof size === 'number' && Number.isFinite(size) ? size : 1;
        } catch (_) {
            return 1;
        }
    }
    _desiredSize() { return this._hwm - this._queueSize; }
    _finishClose() {
        if (this._closed) return;
        // Queued chunks are delivered before done: the close is only final once the queue drains.
        if (this._queue.length > 0) return;
        this._closed = true;
        while (this._waiters.length) this._waiters.shift()({ value: undefined, done: true });
        if (this._reader) this._reader._settleClosed(null);
    }
    /* The spec's pull discipline: pull while desiredSize is positive; a pull request landing
       while a pull is in flight sets pullAgain and is honored when the in-flight pull settles,
       never dropped. A pull that enqueues nothing does not loop — re-pulls are driven by
       reads and the initial call, exactly as measured in real Node (emptyPulls=1). The latch
       covers the whole chain, so no microtask interleaving can deadlock or double-fire it. */
    _callPullIfNeeded() {
        if (!this._pull || this._closed || this._cancelled || this._closeRequested) return;
        if (this._desiredSize() <= 0) return;
        if (this._pulling) {
            this._pullAgain = true;
            return;
        }
        this._pulling = true;
        this._pullAgain = false;
        const stream = this;
        Promise.resolve()
            .then(() => stream._pull(stream._controller))
            .catch((error) => {
                try { stream._controller.error(error); } catch (_) { /* already errored */ }
            })
            .then(() => {
                stream._pulling = false;
                if (stream._pullAgain) {
                    stream._pullAgain = false;
                    stream._callPullIfNeeded();
                }
            });
    }
    get locked() { return this._reader !== null; }
    getReader() {
        if (this._reader) throw invalidState('ReadableStream is locked');
        const stream = this;
        const reader = {
            _released: false,
            _closedPromise: null,
            _closedResolve: null,
            _closedReject: null,
            _settleClosed(error) {
                if (error) {
                    if (this._closedReject) this._closedReject(error);
                } else if (this._closedResolve) {
                    this._closedResolve();
                }
            },
            read() {
                if (reader._released) return Promise.reject(invalidState('The reader is not attached to a stream'));
                if (stream._errored) return Promise.reject(stream._errored);
                if (stream._queue.length) {
                    const value = stream._queue.shift();
                    stream._queueSize -= stream._sizeOf(value);
                    if (stream._closeRequested) stream._finishClose();
                    // Draining the queue raises desiredSize: the spec re-pulls here.
                    stream._callPullIfNeeded();
                    return Promise.resolve({ value, done: false });
                }
                if (stream._closed) return Promise.resolve({ value: undefined, done: true });
                const promise = new Promise((resolve, reject) => {
                    stream._waiters.push((result, error) => (error ? reject(error) : resolve(result)));
                });
                stream._callPullIfNeeded();
                return promise;
            },
            cancel(reason) {
                stream._cancelled = true;
                stream._closed = true;
                while (stream._waiters.length) stream._waiters.shift()({ value: undefined, done: true });
                reader._settleClosed(null);
                if (stream._cancelSource) return Promise.resolve(stream._cancelSource(reason));
                return Promise.resolve();
            },
            releaseLock() {
                if (reader._released) return;
                reader._released = true;
                stream._reader = null;
                // Node truth: a released reader's closed promise settles resolved when nothing
                // is pending; the stream is free for the next reader.
                reader._settleClosed(null);
            },
            get closed() {
                if (!reader._closedPromise) {
                    reader._closedPromise = new Promise((resolve, reject) => {
                        reader._closedResolve = resolve;
                        reader._closedReject = reject;
                    });
                    // Closing before anyone reads `.closed` still settles it: lazily created or
                    // not, the resolution is replayed through the stream state.
                    if (stream._closed && !stream._errored) reader._closedResolve();
                    if (stream._errored) reader._closedReject(stream._errored);
                    // A never-settling promise would deadlock `await reader.closed` probes on a
                    // healthy open stream — which is correct: that is exactly what Node's does.
                    reader._closedPromise.catch(() => {});
                }
                return reader._closedPromise;
            },
        };
        this._reader = reader;
        return reader;
    }
    [Symbol.asyncIterator]() {
        const reader = this.getReader();
        return {
            next: () => reader.read(),
            return: () => reader.cancel().then(() => ({ value: undefined, done: true })),
            [Symbol.asyncIterator]() { return this; },
        };
    }
    cancel(reason) { return this.getReader().cancel(reason); }
    pipeTo() { return Promise.reject(new Error('stream/web pipeTo is not implemented in the Folium runtime')); }
    pipeThrough() { throw new Error('stream/web pipeThrough is not implemented in the Folium runtime'); }
    tee() { throw new Error('stream/web tee is not implemented in the Folium runtime'); }
}

    /* Node truth (v24): ReadableStream.from(iterable) accepts async or sync iterables, throws
       a TypeError for non-iterables, advances the iterator exactly one step per read demand —
       never before the first read — and rejects pending reads with the iterator's own error.
       youtubei.js's direct-URL path wraps its range-request generator in exactly this. */
    WebReadableStream.from = function (iterable) {
        const asyncMethod = iterable != null && iterable[Symbol.asyncIterator];
        const syncMethod = iterable != null && iterable[Symbol.iterator];
        if (typeof asyncMethod !== 'function' && typeof syncMethod !== 'function') {
            throw new TypeError('The argument must be an async or sync iterable');
        }
        const iterator = typeof asyncMethod === 'function'
            ? iterable[Symbol.asyncIterator]()
            : iterable[Symbol.iterator]();
        /* Node truth: cancelling a from-stream awaits the in-flight next() and calls the
           iterator's return() — async-generator queueing makes the wait implicit — so the
           mod's abort path actually runs generator finally blocks (ranged-fetch cleanup).
           The enqueue of a chunk whose next() was in flight across the cancel lands in a
           cancelled controller and throws; the pull chain's catch quiets it, matching
           upstream's discard. */
        const source = {
            async pull(controller) {
                const result = await iterator.next();
                if (result.done) controller.close();
                else controller.enqueue(result.value);
            },
            async cancel() {
                if (typeof iterator.return === 'function') await iterator.return();
            },
        };
        source[LAZY_PULL] = true;
        return new WebReadableStream(source);
    };

    // Node ships ReadableStream as a web-platform global; youtubei.js captures it from globals
    // at vendor evaluation time, so the global install is the fidelity surface, not a shortcut.
    globalThis.ReadableStream = globalThis.ReadableStream || WebReadableStream;
    globalThis.__foliumShimStreamWeb = { ReadableStream: globalThis.ReadableStream };
})();
